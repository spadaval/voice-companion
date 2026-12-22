// CDP has no per-tab permission check. Require an explicit opt-in, use only
// loopback, bypass proxies and never follow a discovery URL or redirect.
use crate::jobs::{Approval, confirm, field, spec};
use anyhow::{Context, Result, bail, ensure};
use async_channel::Sender;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};
use url::Url;

const IO: Duration = Duration::from_secs(8);

struct Page {
    socket: WebSocketStream<TcpStream>,
    seq: u64,
}

impl Page {
    async fn open(port: u16, id: &str) -> Result<Self> {
        ensure!(
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "Invalid target"
        );
        timeout(IO, async {
            let stream = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            let (socket, _) =
                client_async(format!("ws://127.0.0.1:{port}/devtools/page/{id}"), stream).await?;
            Ok(Self { socket, seq: 0 })
        })
        .await?
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.seq += 1;
        let id = self.seq;
        timeout(IO, async {
            self.socket
                .send(Message::text(
                    json!({"id":id,"method":method,"params":params}).to_string(),
                ))
                .await?;
            while let Some(msg) = self.socket.next().await {
                if let Message::Text(text) = msg? {
                    let mut r: Value = serde_json::from_str(&text)?;
                    if r["id"] == id {
                        ensure!(r["error"].is_null(), "CDP failed");
                        return Ok(r["result"].take());
                    }
                }
            }
            bail!("Browser disconnected")
        })
        .await?
    }

    async fn document(&mut self) -> Result<Document> {
        let frame = &self.call("Page.getFrameTree", json!({})).await?["frameTree"]["frame"];
        let url = frame["url"].as_str().context("Missing URL")?;
        let origin = web(url)?.origin().ascii_serialization();
        Ok(Document {
            frame: field(frame, "id")?.into(),
            loader: field(frame, "loaderId")?.into(),
            url: url.into(),
            origin,
        })
    }

    async fn evaluate(
        &mut self,
        context: &Value,
        expression: &str,
        by_value: bool,
    ) -> Result<Value> {
        let r = self
            .call(
                "Runtime.evaluate",
                json!({"expression":expression,"contextId":context,"returnByValue":by_value}),
            )
            .await?;
        ensure!(r["exceptionDetails"].is_null(), "Page changed");
        Ok(r["result"][if by_value { "value" } else { "objectId" }].clone())
    }
}

fn web(s: &str) -> Result<Url> {
    ensure!(s.len() <= 32768, "URL too long");
    let u = Url::parse(s)?;
    ensure!(
        matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none(),
        "Invalid URL"
    );
    Ok(u)
}

#[derive(PartialEq)]
struct Document {
    frame: String,
    loader: String,
    url: String,
    origin: String,
}

#[derive(Default)]
pub struct Browser {
    port: u16,
    listed: Vec<(String, Url)>,
    target: Option<(String, Document)>,
    controls: Vec<(i64, String)>,
}

// Fixed scripts run in a fresh isolated world. No model-supplied JavaScript,
// CSS, cookies, input values, query strings or raw HTML in the page snapshot.
const ELEMENTS: &str = r#"Array.from(document.querySelectorAll('button, a[href], input, textarea, [role="button"]')).filter(e => e.getClientRects().length && !e.disabled && !['password','hidden','file'].includes(e.type)).slice(0,60)"#;
const LABEL: &str = r#"(e => [e.tagName,e.type,(e.innerText || (['submit','button'].includes(e.type) && e.value) || e.ariaLabel || e.placeholder || e.title || '').trim().slice(0,100),e.href || ''])"#;

impl Browser {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            ..Self::default()
        }
    }
    pub fn selected(&self) -> Option<&str> {
        self.target.as_ref().map(|t| t.0.as_str())
    }
    pub fn specs() -> Vec<Value> {
        vec![
            spec(
                "browser_tabs",
                "List opted-in Chromium tabs by title and origin.",
                &[],
            ),
            spec(
                "browser_select",
                "Focus a listed tab by tabId. Remember it for later commands.",
                &["tabId"],
            ),
            spec(
                "browser_read",
                "Read visible text and numbered controls of the selected page.",
                &[],
            ),
            spec(
                "browser_screenshot",
                "Request approval to see one screenshot of the selected viewport.",
                &[],
            ),
            spec(
                "browser_navigate",
                "Navigate selected tab to an explicit HTTP(S) URL after approval.",
                &["url"],
            ),
            spec(
                "browser_click",
                "Highlight and click a control number from the last read after approval.",
                &["number"],
            ),
            spec(
                "browser_type",
                "Highlight and insert text in a text or search field after approval.",
                &["number", "text"],
            ),
        ]
    }

    pub async fn invoke(
        &mut self,
        name: &str,
        args: &Value,
        ui: &Sender<Approval>,
    ) -> Result<Value> {
        let port = self.port;
        if name == "browser_tabs" {
            let tabs: Vec<Value> = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(IO)
                .build()?
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            self.listed.clear();
            let mut out = vec![];
            for tab in tabs.iter().filter(|t| t["type"] == "page") {
                let Ok(url) = web(tab["url"].as_str().unwrap_or_default()) else {
                    continue;
                };
                let id = field(tab, "id")?;
                let title: String = tab["title"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(160)
                    .collect();
                out.push(json!({"tabId":id,"title":title,"origin":url.origin().ascii_serialization(),"selected":self.selected()==Some(id)}));
                self.listed.push((id.into(), url));
            }
            return Ok(json!(out));
        }
        if name == "browser_select" {
            let id = field(args, "tabId")?;
            let (_, url) = self
                .listed
                .iter()
                .find(|t| t.0 == id)
                .context("Not listed")?;
            let mut page = Page::open(port, id).await?;
            let doc = page.document().await?;
            ensure!(
                url.as_str().split('#').next() == Some(doc.url.as_str()),
                "Tab changed"
            );
            page.call("Page.bringToFront", json!({})).await?;
            self.controls.clear();
            self.target = Some((id.into(), doc));
            return Ok(json!({"selected":id}));
        }
        let (id, doc) = self.target.as_ref().context("Select a tab")?;
        let mut page = Page::open(port, id).await?;
        ensure!(&page.document().await? == doc, "Page changed");
        if name == "browser_screenshot" || name == "browser_navigate" {
            let url = if name == "browser_navigate" {
                Some(web(field(args, "url")?)?)
            } else {
                None
            };
            page.call("Page.bringToFront", json!({})).await?;
            let action = match &url {
                Some(u) => format!("Navigate to {u}"),
                None => "Share a screenshot of this tab with OpenAI".into(),
            };
            confirm(ui, format!("{}\n{action}", doc.origin)).await?;
            ensure!(&page.document().await? == doc, "Page changed");
            if let Some(url) = url {
                self.target = None;
                let r = page
                    .call("Page.navigate", json!({"url":url.as_str()}))
                    .await?;
                ensure!(r["errorText"].is_null(), "Navigation failed");
                return Ok(json!(
                    "Navigation requested. Relist and select after loading."
                ));
            }
            let r = page
                .call(
                    "Page.captureScreenshot",
                    json!({"format":"jpeg","quality":70,"captureBeyondViewport":false}),
                )
                .await?;
            ensure!(&page.document().await? == doc, "Page changed");
            let image = r["data"]
                .as_str()
                .filter(|s| s.len() < 5_000_000)
                .context("No image")?;
            return Ok(json!(format!("data:image/jpeg;base64,{image}")));
        }
        let world = page
            .call("Page.createIsolatedWorld", json!({"frameId":doc.frame}))
            .await?;
        let context = &world["executionContextId"];
        if name == "browser_read" {
            self.controls.clear();
            let mut nodes = Vec::new();
            let text = page
                .evaluate(
                    context,
                    "(document.body?.innerText || '').slice(0,6000)",
                    true,
                )
                .await?;
            let list = page
                .evaluate(
                    context,
                    &format!("globalThis.fields={ELEMENTS};fields.map({LABEL})"),
                    true,
                )
                .await?;
            let mut controls = vec![];
            for (index, label) in list.as_array().context("No controls")?.iter().enumerate() {
                let object = page
                    .evaluate(context, &format!("fields[{index}]"), false)
                    .await?;
                let node = page
                    .call("DOM.describeNode", json!({"objectId":object}))
                    .await?;
                let backend = node["node"]["backendNodeId"]
                    .as_i64()
                    .context("Invalid control")?;
                nodes.push((backend, label.to_string()));
                controls.push(
                    json!({"number":index+1,"tag":label[0],"type":label[1],"label":label[2]}),
                );
            }
            ensure!(&page.document().await? == doc, "Page changed");
            self.controls = nodes;
            return Ok(json!({"text":text,"controls":controls}));
        }
        ensure!(
            matches!(name, "browser_click" | "browser_type"),
            "Unknown tool"
        );
        let index = field(args, "number")?
            .parse::<usize>()?
            .checked_sub(1)
            .context("Invalid index")?;
        let (node, label) = self.controls.get(index).context("Read controls first")?;
        let identity: Value = serde_json::from_str(label)?;
        if let Some(href) = identity[3].as_str().filter(|s| !s.is_empty()) {
            web(href)?;
        }
        let object = page
            .call(
                "DOM.resolveNode",
                json!({"backendNodeId":node,"executionContextId":context}),
            )
            .await?["object"]["objectId"]
            .clone();
        page.call("Page.bringToFront", json!({})).await?;
        page.call("DOM.enable", json!({})).await?;
        page.call("Overlay.enable", json!({})).await?;
        page.call("DOM.scrollIntoViewIfNeeded", json!({"objectId":object}))
            .await?;
        page.call("Overlay.highlightNode",json!({"objectId":object,"highlightConfig":{"contentColor":{"r":80,"g":230,"b":165,"a":0.45}}})).await?;
        let text = if name == "browser_type" {
            Some(field(args, "text")?)
        } else {
            None
        };
        let action = match text {
            Some(s) => format!("Insert {s:?}"),
            None => "Click".to_owned(),
        };
        confirm(
            ui,
            format!(
                "{}\n{action} on highlighted control {}\n{} {}\n{}",
                doc.origin,
                index + 1,
                identity[0],
                identity[2],
                identity[3]
            ),
        )
        .await?;
        page.call("Page.bringToFront", json!({})).await?;
        ensure!(&page.document().await? == doc, "Page changed");
        let script = format!(
            r#"function(label, text) {{
          if (!this.isConnected || !this.getClientRects().length || this.disabled || JSON.stringify({LABEL}(this)) !== label) return false;
          if (text === null) this.click();
          else {{
            if (!['text','search','textarea'].includes(this.type) || this.readOnly) return false;
            this.focus();
            if (document.activeElement !== this || JSON.stringify({LABEL}(this)) !== label || !document.execCommand('insertText', false, text)) return false;
          }}
          return true;
        }}"#
        );
        let result = page
            .call(
                "Runtime.callFunctionOn",
                json!({"objectId":object,"functionDeclaration":script,
            "arguments":[{"value":label},{"value":text}],"returnByValue":true}),
            )
            .await?;
        ensure!(result["result"]["value"] == true, "Action failed");
        self.controls.clear();
        Ok(json!(
            "Interaction dispatched. Read again to verify the result."
        ))
    }
}

#[test]
fn only_web_pages_without_credentials() {
    for u in [
        "file:///test",
        "javascript:void(0)",
        "chrome://settings",
        "https://user:example@localhost/",
    ] {
        assert!(web(u).is_err())
    }
    assert!(web("https://example.org/").is_ok());
}
