// The CLI owns sign-in and signaling. No tokens or session descriptions go to disk.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdout, Command},
    time::timeout,
};

const PROMPT: &str = "You are a conversational voice companion. Speak naturally and briefly. Answer questions yourself in voice. You have no access to files, browser, or apps. Never claim to have taken actions. If interrupted, abandon all unsaid material from the earlier request permanently. Answer only the new request.";

pub struct Signaling {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
    _cwd: tempfile::TempDir,
}

fn codex_command() -> Command {
    let mut command =
        Command::new(std::env::var_os("COMPANION_CODEX").unwrap_or_else(|| "codex".into()));
    #[cfg(target_os = "macos")]
    command.env("PATH", mac_cli_path(std::env::var_os("PATH")));
    command
        .args(["app-server", "--listen", "stdio://"])
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

// Finder launches with a minimal PATH. Extend only the CLI child's search path
// so both the native executable and wrappers using /usr/bin/env find Homebrew.
#[cfg(target_os = "macos")]
fn mac_cli_path(path: Option<std::ffi::OsString>) -> std::ffi::OsString {
    let mut path = path
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
    path.push(":/opt/homebrew/bin:/usr/local/bin");
    path
}

impl Signaling {
    pub async fn open() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let mut child = codex_command()
            .current_dir(dir.path())
            .spawn()
            .context("Codex CLI unavailable")?;
        let lines =
            BufReader::new(child.stdout.take().context("Codex output unavailable")?).lines();
        let mut rpc = Self {
            child,
            lines,
            _cwd: dir,
        };
        rpc.request(
            1,
            "initialize",
            json!({
                "clientInfo":{"name":"voice_companion","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":true}
            }),
        )
        .await?;
        rpc.send(json!({"method":"initialized"})).await?;
        let account = rpc
            .request(2, "account/read", json!({"refreshToken":false}))
            .await?;
        ensure!(
            account["account"]["type"] == "chatgpt",
            "Run codex login first"
        );
        Ok(rpc)
    }

    pub async fn answer(mut self, offer: String) -> Result<String> {
        let thread = self
            .request(
                3,
                "thread/start",
                json!({
                    "ephemeral":true,"sandbox":"read-only","approvalPolicy":"never",
                    "config":{"mcp_servers":{},"features.apps":false},
                    "cwd": self._cwd.path()
                }),
            )
            .await?;
        let id = thread["thread"]["id"].as_str().context("No Codex thread")?;
        self.send(json!({"method":"thread/realtime/start","id":4,"params":{
            "threadId":id,"version":"v3","model":"gpt-live-1.2","outputModality":"audio",
            "includeStartupContext":false,"clientManagedHandoffs":true,"delegationAckFiller":false,
            "transport":{"type":"webrtc","sdp":offer},"prompt":PROMPT
        }}))
        .await?;
        let sdp = loop {
            let v = self.next().await?;
            if let Some(answer) = answer_from(&v, id) {
                break answer.to_owned();
            }
        };
        // Keeping this helper connected can start automatic Codex turns even with
        // clientManagedHandoffs. Detach before any microphone data can reach Live.
        drop(self.child.stdin.take());
        let status = timeout(Duration::from_secs(3), async {
            // Drain final acknowledgements so a full pipe cannot block exit.
            while self.lines.next_line().await?.is_some() {}
            self.child.wait().await
        })
        .await
        .context("Codex did not detach")??;
        ensure!(status.success(), "Codex failed to detach");
        Ok(sdp)
    }

    async fn send(&mut self, message: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(b'\n');
        self.child
            .stdin
            .as_mut()
            .context("Codex closed")?
            .write_all(&bytes)
            .await?;
        Ok(())
    }

    async fn next(&mut self) -> Result<Value> {
        let line = self.lines.next_line().await?.context("Codex exited")?;
        let v: Value = serde_json::from_str(&line).context("Invalid Codex reply")?;
        if !v["error"].is_null() || v["method"] == "thread/realtime/error" {
            // Don't expose server payloads, which may include private session data.
            bail!("Codex rejected voice setup");
        }
        if v["method"] == "thread/realtime/closed" {
            bail!("Live session closed");
        }
        if v.get("method").is_some() && v.get("id").is_some() {
            bail!("Unexpected Codex request");
        }
        Ok(v)
    }

    async fn request(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"id":id,"method":method,"params":params}))
            .await?;
        loop {
            let mut v = self.next().await?;
            if v["id"] == id {
                return Ok(v["result"].take());
            }
        }
    }
}

fn answer_from<'a>(v: &'a Value, thread: &str) -> Option<&'a str> {
    if v["method"] == "thread/realtime/sdp" && v["params"]["threadId"] == thread {
        v["params"]["sdp"].as_str()
    } else if v["id"] == 4 {
        v["result"]["sdp"].as_str()
    } else {
        None
    }
}

#[test]
fn ignores_acknowledgement_and_other_threads() {
    assert_eq!(answer_from(&json!({"id":4,"result":{}}), "a"), None);
    let msg = json!({"method":"thread/realtime/sdp","params":{"threadId":"b","sdp":"answer"}});
    assert_eq!(answer_from(&msg, "a"), None);
    assert_eq!(answer_from(&msg, "b"), Some("answer"));
}

#[cfg(target_os = "macos")]
#[test]
fn finder_cli_path_keeps_explicit_directories_first() {
    let default = mac_cli_path(None);
    assert_eq!(
        default,
        "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin"
    );
    assert_eq!(mac_cli_path(Some("".into())), default);
    assert_eq!(
        mac_cli_path(Some("/custom/bin:/bin".into())),
        "/custom/bin:/bin:/opt/homebrew/bin:/usr/local/bin"
    );
}
