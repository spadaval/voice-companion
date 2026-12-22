//! Life on Rails: the user's notes, tasks and day. LoR answers only its owner's
//! own devices, so there is no key here. This client only reads.
use crate::{
    jobs::{Link, field, spec},
    settings::Settings,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

const RESPONSE_BYTES: usize = 1024 * 1024;
const TASKS: usize = 40;

pub struct Lor {
    base: String,
    http: reqwest::Client,
}

impl Lor {
    pub fn new(settings: &Settings) -> Option<Self> {
        Some(Self {
            base: settings.lor_url()?,
            http: reqwest::Client::builder()
                .use_rustls_tls()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(4))
                .timeout(Duration::from_secs(15))
                .build()
                .ok()?,
        })
    }

    /// The T3 thread of the assistant that works in the background.
    pub async fn thread(&self) -> Result<Option<String>> {
        let reply = self.get("voice/thread", &[]).await?;
        ensure!(reply.get("thread").is_some(), "Not LoR");
        Ok(reply["thread"].as_str().map(str::to_owned))
    }

    pub fn specs() -> Vec<Value> {
        vec![
            spec(
                "lor_search",
                "Search all of the user's notes, plus their goals, tasks and people. Use a few telling words. Returns matching lines and each note's path.",
                &["query"],
            ),
            spec(
                "lor_read",
                "Read a note by a path from lor_search. from is 0, or the next value of the previous part of a long note.",
                &["path", "from"],
            ),
            spec(
                "lor_today",
                "The user's day: calendar, time spent, habits, people to contact, goals and the assistant's queue.",
                &[],
            ),
            spec(
                "lor_tasks",
                "The user's open tasks, soonest due first.",
                &[],
            ),
        ]
    }

    pub async fn invoke(&self, name: &str, args: &Value, links: &mut Vec<Link>) -> Result<Value> {
        match name {
            "lor_search" => {
                self.get("voice/search", &[("q", field(args, "query")?)])
                    .await
            }
            "lor_read" => {
                // LoR gives the next part as a number, and it may come back as one.
                let from = match &args["from"] {
                    Value::String(from) => from.clone(),
                    Value::Null => "0".into(),
                    from => from.to_string(),
                };
                let note = self
                    .get(
                        "voice/note",
                        &[("path", field(args, "path")?), ("from", &from)],
                    )
                    .await?;
                if let Some(url) = self.address(&note["url"]) {
                    links.push(Link {
                        label: field(&note, "title")
                            .or_else(|_| field(&note, "path"))?
                            .into(),
                        detail: field(&note, "path")?.into(),
                        url,
                    });
                }
                Ok(note)
            }
            "lor_today" => self.get("voice/today", &[]).await,
            "lor_tasks" => Ok(tasks(&self.get("tasks", &[]).await?)),
            _ => bail!("Unknown operation"),
        }
    }

    /// A note opens where LoR says: on another site, or on LoR itself.
    fn address(&self, url: &Value) -> Option<String> {
        let url = Url::parse(&self.base).ok()?.join(url.as_str()?).ok()?;
        matches!(url.scheme(), "http" | "https").then(|| url.into())
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let mut response = self
            .http
            .get(format!("{}/device/{path}", self.base))
            .query(query)
            .send()
            .await?
            .error_for_status()?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                body.len() + chunk.len() <= RESPONSE_BYTES,
                "LoR's answer is too long"
            );
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).context("Not LoR")
    }
}

fn tasks(reply: &Value) -> Value {
    let rows = reply["tasks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let short = rows.iter().take(TASKS).map(|task| {
        json!({"title":task["title"],"due":task["due"],"overdue":task["overdue"],
            "for":task["parent"],"waitingOn":task["waiting_on"],"withAssistant":task["agent"]})
    });
    json!({"today":reply["today"],"openTasks":reply["open"],"soonest":short.collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    /// Answers one request like LoR and returns its request line.
    async fn serve(listener: TcpListener, status: &str, body: Value) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0; 4096];
        let length = stream.read(&mut request).await.unwrap();
        let body = body.to_string();
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(reply.as_bytes()).await.unwrap();
        String::from_utf8_lossy(&request[..length])
            .lines()
            .next()
            .unwrap()
            .to_owned()
    }

    async fn lor() -> (TcpListener, Lor) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let settings = Settings {
            lor: Some(format!("http://{}", listener.local_addr().unwrap())),
            ..Settings::default()
        };
        (listener, Lor::new(&settings).unwrap())
    }

    #[tokio::test]
    async fn a_note_that_was_read_can_be_opened() {
        for (url, opened) in [
            (
                json!("https://github.com/example/vault/blob/main/Boat.md"),
                "https://github.com/",
            ),
            (json!("/notes?slug=briefs%2F1"), "http://127.0.0.1:"),
        ] {
            let (listener, lor) = lor().await;
            let mut links = vec![];
            let args = json!({"path":"Plans/Night boat.md","from":"0"});
            let note = json!({"path":"Plans/Night boat.md","title":"Night boat","url":url,"text":"Spring.","next":null});
            let (line, read) = tokio::join!(
                serve(listener, "200 OK", note),
                lor.invoke("lor_read", &args, &mut links)
            );
            assert_eq!(
                line,
                "GET /device/voice/note?path=Plans%2FNight+boat.md&from=0 HTTP/1.1"
            );
            assert_eq!(read.unwrap()["text"], "Spring.");
            assert_eq!(links[0].label, "Night boat");
            assert!(links[0].url.starts_with(opened), "{}", links[0].url);
        }
    }

    #[tokio::test]
    async fn the_next_part_of_an_untitled_note_can_be_read() {
        let (listener, lor) = lor().await;
        let mut links = vec![];
        let args = json!({"path":"Log.md","from":16000});
        let note =
            json!({"path":"Log.md","title":" ","url":"/notes?slug=x","text":"End.","next":null});
        let (line, read) = tokio::join!(
            serve(listener, "200 OK", note),
            lor.invoke("lor_read", &args, &mut links)
        );
        assert!(line.contains("from=16000"), "{line}");
        assert!(read.is_ok());
        assert_eq!(links[0].label, "Log.md");
    }

    #[tokio::test]
    async fn a_refusal_or_an_unsafe_link_is_not_an_answer() {
        let (listener, lor) = lor().await;
        assert!(lor.address(&json!("javascript:alert(1)")).is_none());
        assert!(lor.address(&Value::Null).is_none());
        let mut links = vec![];
        let args = json!({"query":"boat"});
        let (_, found) = tokio::join!(
            serve(listener, "403 Forbidden", json!({})),
            lor.invoke("lor_search", &args, &mut links)
        );
        assert!(found.is_err() && links.is_empty());
    }

    #[test]
    fn tasks_are_cut_to_what_is_spoken() {
        let task = json!({"id":"x","title":"Paint","due":"2026-12-24","overdue":false,"parent":"Boat","waiting_on":null,"agent":false,"flagged":true});
        let reply = json!({"today":"2026-12-23","open":60,"tasks":vec![task; 60]});
        let short = tasks(&reply);
        assert_eq!(short["openTasks"], 60);
        assert_eq!(short["soonest"].as_array().unwrap().len(), TASKS);
        assert_eq!(short["soonest"][0]["for"], "Boat");
        assert!(short["soonest"][0]["id"].is_null());
    }
}
