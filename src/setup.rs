//! What the settings page shows and does: say what LoRA can reach
//! and sign in through the Codex CLI, which opens the browser itself.
use crate::{codex, lor::Lor, settings::Settings};
use anyhow::{Context, Result, ensure};
use async_channel::{Receiver, Sender};
use serde_json::Value;
use std::time::Duration;
use tokio::time::timeout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Check,
    SignIn,
    ConnectT3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Checking,
    Connected,
    SignedOut,
    /// The Codex CLI is not installed, T3 is not registered, or LoR did not answer.
    Missing,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub codex: Status,
    pub t3: Status,
    pub lor: Status,
}

/// Long enough to finish signing in on a web page.
const SIGN_IN: Duration = Duration::from_secs(300);

/// Each task carries a number and its report returns it, so the page can tell
/// an answer to its last click from an older one.
pub async fn run(tasks: Receiver<(u64, Task)>, reports: Sender<(u64, Report)>) {
    while let Ok((mut number, mut task)) = tasks.recv().await {
        loop {
            // A newer click replaces a sign-in the user gave up on.
            tokio::select! {
                biased;
                newer = tasks.recv() => {
                    let Ok(newer) = newer else { return };
                    (number, task) = newer;
                }
                report = perform(task) => {
                    if reports.send((number, report)).await.is_err() {
                        return;
                    }
                    break;
                }
            }
        }
    }
}

async fn perform(task: Task) -> Report {
    let settings = Settings::load().unwrap_or_default();
    // The statuses below say what is still missing, so a failure needs no other report.
    let _ = match task {
        Task::Check => Ok(()),
        Task::SignIn => cli(&["login"], SIGN_IN).await.map(|_| ()),
        Task::ConnectT3 => connect_t3(&settings).await,
    };
    let (codex, t3, lor) =
        tokio::join!(codex_status(), t3_status(&settings), lor_status(&settings));
    Report { codex, t3, lor }
}

async fn connect_t3(settings: &Settings) -> Result<()> {
    let url = settings.t3_url().context("No server")?;
    // Adding it again also turns on a server that was disabled.
    let ready = registered()
        .await?
        .is_some_and(|server| server["enabled"] != false && url_of(&server) == Some(url.clone()));
    if !ready {
        cli(&["mcp", "add", codex::T3_SERVER, "--url", &url], SIGN_IN).await?;
    }
    if t3_status(settings).await != Status::Connected {
        cli(&["mcp", "login", codex::T3_SERVER], SIGN_IN).await?;
    }
    Ok(())
}

async fn cli(args: &[&str], limit: Duration) -> Result<String> {
    let output = timeout(limit, codex::cli()?.args(args).output()).await??;
    ensure!(output.status.success(), "Codex command failed");
    // `login status` answers on the error output.
    let text = [output.stdout, output.stderr].map(String::from_utf8);
    let [out, err] = text;
    Ok(if args == ["login", "status"] {
        err? + &out?
    } else {
        out?
    })
}

const QUICK: Duration = Duration::from_secs(15);

async fn codex_status() -> Status {
    if codex::cli().is_err() {
        return Status::Missing;
    }
    match cli(&["login", "status"], QUICK).await {
        // Calls need a ChatGPT login. An API key does not count.
        Ok(status) if status.contains("ChatGPT") => Status::Connected,
        _ => Status::SignedOut,
    }
}

async fn registered() -> Result<Option<Value>> {
    let servers: Vec<Value> = serde_json::from_str(&cli(&["mcp", "list", "--json"], QUICK).await?)?;
    Ok(servers
        .into_iter()
        .find(|server| server["name"] == codex::T3_SERVER))
}

fn url_of(server: &Value) -> Option<String> {
    server["transport"]["url"].as_str().map(str::to_owned)
}

async fn t3_status(settings: &Settings) -> Status {
    registered()
        .await
        .ok()
        .flatten()
        .map_or(Status::Missing, |server| {
            t3_state(&server, settings.t3_url().as_deref())
        })
}

fn t3_state(server: &Value, wanted: Option<&str>) -> Status {
    match server["auth_status"].as_str() {
        _ if server["enabled"] == false => Status::Missing,
        // Registered for another server than the one on the settings page.
        _ if wanted.is_some_and(|url| url_of(server).as_deref() != Some(url)) => Status::Missing,
        Some("not_logged_in") => Status::SignedOut,
        // Codex could not ask the server.
        Some("unknown") => Status::Missing,
        _ => Status::Connected,
    }
}

async fn lor_status(settings: &Settings) -> Status {
    match Lor::new(settings) {
        Some(lor) if lor.thread().await.is_ok() => Status::Connected,
        _ => Status::Missing,
    }
}

#[test]
fn t3_is_connected_only_when_signed_in_to_the_chosen_server() {
    let state = |auth: &str, enabled: bool, wanted: Option<&str>| {
        let server = serde_json::json!({
            "enabled":enabled,"auth_status":auth,
            "transport":{"url":"https://home.example.net/mcp"},
        });
        t3_state(&server, wanted)
    };
    let home = Some("https://home.example.net/mcp");
    assert_eq!(state("o_auth", true, home), Status::Connected);
    assert_eq!(state("o_auth", true, None), Status::Connected);
    assert_eq!(state("not_logged_in", true, home), Status::SignedOut);
    assert_eq!(state("unknown", true, home), Status::Missing);
    assert_eq!(state("o_auth", false, home), Status::Missing);
    let other = Some("https://other.example.net/mcp");
    assert_eq!(state("o_auth", true, other), Status::Missing);
}
