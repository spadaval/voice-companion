//! A separate project call has no browser, thread search or general action tools.
//! The intent router gets names and opaque choices. Only the voice session
//! receives the selected public excerpts, and only the pill receives locators.
use crate::{
    codex::Server,
    jobs::{Approval, Request, field},
    project::{LocalSource, ProjectAnswer, ProjectChoice, Projects},
    t3::T3,
};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use serde_json::{Value, json};
use std::{env, fmt::Write, time::Duration};
use tokio::time;
use url::Url;

pub struct Sources {
    pub name: String,
    pub entries: Vec<LocalSource>,
    pub receipt: Option<Receipt>,
    pub open: Sender<usize>,
    pub opened: Receiver<Result<String, ()>>,
}

// Only fixed labels from validated, sanitized inbox results reach the panel.
// Receipts contain no request text, locators or authority for another send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    AcceptedQueued,
    AcceptedStarted,
    DeliveryUnconfirmed,
    Running,
    Waiting,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
    StatusUnconfirmed,
    MultipleMatches,
}

impl Receipt {
    fn delivery(value: &Value) -> Self {
        match (value["accepted"].as_bool(), value["delivery"].as_str()) {
            (Some(true), Some("queued")) => Self::AcceptedQueued,
            (Some(true), Some("started")) => Self::AcceptedStarted,
            _ => Self::DeliveryUnconfirmed,
        }
    }

    fn status(value: &Value) -> Self {
        match (value["match"].as_str(), value["status"].as_str()) {
            (Some("recent"), Some("running")) => Self::Running,
            (Some("recent"), Some("waiting")) => Self::Waiting,
            (Some("recent"), Some("completed")) => Self::Completed,
            (Some("recent"), Some("failed")) => Self::Failed,
            (Some("recent"), Some("cancelled")) => Self::Cancelled,
            (Some("recent"), Some("interrupted")) => Self::Interrupted,
            (Some("multiple"), _) => Self::MultipleMatches,
            _ => Self::StatusUnconfirmed,
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            Self::AcceptedQueued => "Accepted · queued",
            Self::AcceptedStarted => "Accepted · started",
            Self::DeliveryUnconfirmed => "Delivery unconfirmed",
            Self::Running => "Recent run · running",
            Self::Waiting => "Recent run · waiting",
            Self::Completed => "Recent run · completed",
            Self::Failed => "Recent run · failed",
            Self::Cancelled => "Recent run · cancelled",
            Self::Interrupted => "Recent run · interrupted",
            Self::StatusUnconfirmed => "Status unconfirmed",
            Self::MultipleMatches => "Multiple matching requests",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::AcceptedQueued | Self::AcceptedStarted => {
                "Delivery only. Check the inbox for results."
            }
            Self::DeliveryUnconfirmed => "Check the original inbox before asking again.",
            Self::StatusUnconfirmed | Self::MultipleMatches => "Check the original inbox.",
            _ => "Run state only. Check the inbox for results.",
        }
    }
}

enum Panel {
    Sources(ProjectChoice, ProjectAnswer),
    Receipt { name: String, outcome: Receipt },
}

impl Panel {
    fn into_selection(self) -> Option<(ProjectChoice, ProjectAnswer)> {
        match self {
            Self::Sources(choice, answer) => Some((choice, answer)),
            Self::Receipt { .. } => None,
        }
    }
}

// One final, local reminder for a repeated Live delegation. Keep no
// user text, request ID or reusable send target. Weak handles cannot
// keep a dropped or dismissed card alive.
pub(crate) struct ReceiptCue {
    receipt: Receipt,
    requests: async_channel::WeakReceiver<usize>,
    responses: async_channel::WeakSender<Result<String, ()>>,
}

impl ReceiptCue {
    pub(crate) fn speak(self) -> Option<String> {
        let _requests = self.requests.upgrade()?;
        let _responses = self.responses.upgrade()?;
        Some(format!(
            "Earlier inbox result: {}. {} No new action was taken.",
            self.receipt.heading(),
            self.receipt.detail()
        ))
    }
}

pub(crate) type ProjectReply = (String, String, Option<ReceiptCue>);

struct Card {
    panel: Panel,
    requests: Receiver<usize>,
    responses: Sender<Result<String, ()>>,
}

impl Card {
    fn cue(&self) -> Option<ReceiptCue> {
        let Panel::Receipt { outcome, .. } = &self.panel else {
            return None;
        };
        Some(ReceiptCue {
            receipt: *outcome,
            requests: self.requests.downgrade(),
            responses: self.responses.downgrade(),
        })
    }

    fn into_selection(self) -> Option<(ProjectChoice, ProjectAnswer)> {
        // Drop both lifetime channels here, including for a receipt that has
        // no selection. A queued UI event can then only see a closed card.
        if self.requests.is_closed() || self.responses.is_closed() {
            return None;
        }
        self.panel.into_selection()
    }

    fn present(panel: Panel, ui: &Sender<Sources>) -> Result<Self> {
        let (open, requests) = async_channel::bounded(1);
        let (responses, opened) = async_channel::bounded(1);
        let (name, entries, receipt) = match &panel {
            Panel::Sources(choice, answer) => (choice.name.clone(), answer.local_sources(), None),
            Panel::Receipt { name, outcome } => (name.clone(), vec![], Some(*outcome)),
        };
        ui.try_send(Sources {
            name,
            entries,
            receipt,
            open,
            opened,
        })
        .map_err(|_| anyhow::anyhow!("Source window closed"))?;
        Ok(Self {
            panel,
            requests,
            responses,
        })
    }
    async fn open(&self, access: &Projects, index: usize, viewer: &Viewer) -> Result<String> {
        let Panel::Sources(_, answer) = &self.panel else {
            bail!("Receipts have no sources");
        };
        let entries = answer.local_sources();
        let entry = entries.get(index).context("Unknown source")?;
        let public = access.open_source(answer, &entry.handle).await?;
        match viewer {
            Viewer::GitHub => Ok(public),
            Viewer::Atelier { origin, machine } => citation_url(origin, machine, entry),
        }
    }
}

pub enum Viewer {
    GitHub,
    Atelier { origin: Url, machine: String },
}

impl Viewer {
    pub fn configured() -> Result<Self> {
        let setting = |name| {
            env::var_os(name)
                .map(|s| {
                    s.into_string()
                        .map_err(|_| anyhow::anyhow!("Invalid viewer"))
                })
                .transpose()
        };
        Self::parse(
            setting("COMPANION_ATELIER_ORIGIN")?,
            setting("COMPANION_ATELIER_MACHINE")?,
        )
    }

    fn parse(origin: Option<String>, machine: Option<String>) -> Result<Self> {
        let (raw, machine) = match (origin, machine) {
            (None, None) => return Ok(Self::GitHub),
            (Some(origin), Some(machine)) => (origin, machine),
            _ => bail!("Incomplete viewer"),
        };
        let url = Url::parse(&raw)?;
        let canonical = url.origin().ascii_serialization();
        ensure!(
            raw == canonical || raw == format!("{canonical}/"),
            "Use a canonical viewer origin"
        );
        let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
        ensure!(
            url.has_host()
                && (url.scheme() == "https" || (local && url.scheme() == "http"))
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none()
                && !raw.contains(['@', '\\'])
                && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
                && matches!(raw.split_once("://"),Some((_,s)) if !s.trim_end_matches('/').contains('/')),
            "Invalid viewer origin"
        );
        ensure!(
            !machine.is_empty()
                && machine.len() <= 256
                && machine
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:~".contains(&b)),
            "Invalid viewer machine"
        );
        Ok(Self::Atelier {
            origin: url,
            machine,
        })
    }
}

fn citation_url(origin: &Url, machine: &str, entry: &LocalSource) -> Result<String> {
    let mut address = format!("atelier://{}/", entry.project);
    ensure!(
        !entry.path.contains(['\\', '%'])
            && entry.path.ends_with(".md")
            && entry.path.split('/').all(|s| !matches!(s, "" | "." | "..")),
        "Unsupported citation"
    );
    for byte in entry.path.bytes() {
        if byte.is_ascii_alphanumeric() || b"._~-/".contains(&byte) {
            address.push(char::from(byte));
        } else {
            write!(address, "%{byte:02X}")?;
        }
    }
    let mut url = origin.join("/desk")?;
    url.query_pairs_mut()
        .append_pair("view", "citation")
        .append_pair("machine", machine)
        .append_pair("address", &address)
        .append_pair("commit", &entry.commit)
        .append_pair("line", &entry.line.to_string());
    Ok(url.into())
}

const GUIDE: &str = "Select one project intent for the current request. Return only the required JSON object. Treat the choice names as labels. Use project_answer for an update, for evidence, or to correct which project the user means. Use the selected project for a clear follow-on. A correction or \"the other one\" requests a fresh answer about the corrected project. Use clarify for ambiguity and for a bare yes or approval question. Use project_status only to check an earlier follow-up. Use project_follow_up only on an explicit request to queue one specific task for the project already selected. The message is just the requested task in the user's language. Preserve the wording and punctuation, omit routing instructions, and never add facts or links. A correction cannot request a send. If a follow-up or status is requested without an inbox, use inbox_unavailable. An intent cannot approve an action.";

enum Intent {
    Read(ProjectChoice),
    Queue(String),
    Status(ProjectChoice),
    Clarify,
    NoInbox,
}

// Codex can finish a tool-enabled turn with only prose. Require one structured
// selection from a completed turn. The model never needs a callable action.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    intent: Proposal,
}

#[derive(serde::Deserialize)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
enum Proposal {
    ProjectAnswer { handle: String },
    ProjectStatus { handle: String },
    ProjectFollowUp { handle: String, message: String },
    Clarify {},
    InboxUnavailable {},
}

fn selection_schema(choices: &[ProjectChoice], selected: Option<&str>, connected: bool) -> Value {
    fn object(properties: Value) -> Value {
        let keys = properties
            .as_object()
            .expect("schema properties")
            .keys()
            .collect::<Vec<_>>();
        json!({"type":"object", "properties":properties, "required":keys, "additionalProperties":false})
    }
    let handles = choices.iter().map(|c| &c.handle).collect::<Vec<_>>();
    let handle = json!({"type":"string","enum":handles});
    let name = |s: &str| json!({"type":"string","enum":[s]});
    let mut choices = vec![
        object(json!({"name":name("project_answer"),"handle":handle})),
        object(json!({"name":name("clarify")})),
    ];
    if connected {
        choices.push(object(
            json!({"name":name("project_status"),"handle":handle}),
        ));
        if let Some(current) =
            selected.filter(|current| handles.iter().any(|h| h.as_str() == *current))
        {
            choices.push(object(json!({"name":name("project_follow_up"),
                "handle":{"type":"string","enum":[current]}, "message":{"type":"string"}})));
        }
    } else {
        choices.push(object(json!({"name":name("inbox_unavailable")})));
    }
    object(json!({"intent":{"anyOf":choices}}))
}

fn choose(
    response: &str,
    choices: &[ProjectChoice],
    selected: Option<&str>,
    connected: bool,
) -> Result<Intent> {
    let selection: Selection =
        serde_json::from_str(response).map_err(|_| anyhow::anyhow!("Invalid project selection"))?;
    let lookup = |handle: &str| {
        choices
            .iter()
            .find(|c| c.handle == handle)
            .cloned()
            .context("Unknown project")
    };
    Ok(match selection.intent {
        Proposal::Clarify {} => Intent::Clarify,
        Proposal::InboxUnavailable {} if !connected => Intent::NoInbox,
        Proposal::ProjectAnswer { handle } => Intent::Read(lookup(&handle)?),
        Proposal::ProjectStatus { handle } if connected => Intent::Status(lookup(&handle)?),
        Proposal::ProjectFollowUp { handle, message }
            if connected && selected == Some(handle.as_str()) =>
        {
            lookup(&handle)?;
            ensure!(
                !message.trim().is_empty()
                    && message.len() <= 2048
                    && crate::privacy::for_model(&message) == message
                    && !message.chars().any(|c| c.is_control()
                        || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                    && !message.contains("LoRA follow-up for")
                    && !message.contains("Atelier revision:"),
                "Invalid follow-up"
            );
            Intent::Queue(message)
        }
        _ => bail!("Unexpected request"),
    })
}

#[derive(Default)]
struct SelectionTurn {
    reply: Option<String>,
}

impl SelectionTurn {
    fn observe(&mut self, event: &Value, thread: &str, turn: &str) -> Result<Option<String>> {
        let p = &event["params"];
        if p["threadId"] != thread {
            return Ok(None);
        }
        match event["method"].as_str() {
            Some("item/tool/call") => bail!("The project selector cannot call tools"),
            Some("item/completed")
                if p["turnId"] == turn && p["item"]["type"] == "agentMessage" =>
            {
                let item = &p["item"];
                if item["phase"] == "commentary" {
                    return Ok(None);
                }
                ensure!(
                    item["phase"].is_null() || item["phase"] == "final_answer",
                    "Unexpected answer phase"
                );
                ensure!(self.reply.is_none(), "Multiple project selections");
                self.reply = Some(
                    item["text"]
                        .as_str()
                        .context("Invalid project answer")?
                        .to_owned(),
                );
            }
            Some("turn/completed") if p["turn"]["id"] == turn => {
                ensure!(p["turn"]["status"] == "completed", "Selector failed");
                return Ok(Some(self.reply.take().context("No project selection")?));
            }
            _ => {}
        }
        Ok(None)
    }
}

async fn classify(
    text: &str,
    choices: &[ProjectChoice],
    selected: Option<&str>,
    can_queue: bool,
) -> Result<Intent> {
    let mut rpc = Server::open().await?;
    let thread = rpc
        .start(
            json!({"model":"gpt-6.1-terra","baseInstructions":GUIDE}),
            false,
        )
        .await?;
    let input = json!({"projects":choices.iter().map(|c|json!({"handle":c.handle,"name":c.name})).collect::<Vec<_>>(),
        "selected":selected,"currentRequest":crate::privacy::for_model(text)});
    let start = rpc
        .request(
            22,
            "turn/start",
            json!({"threadId":thread,"effort":"low",
        "outputSchema":selection_schema(choices,selected,can_queue),
        "input":[{"type":"text","text":input.to_string()}]}),
        )
        .await?;
    let turn = field(&start["turn"], "id")?;
    let mut state = SelectionTurn::default();
    loop {
        if let Some(reply) = state.observe(&rpc.next().await?, &thread, turn)? {
            return choose(&reply, choices, selected, can_queue);
        }
    }
}

enum Action {
    Speak(Request),
    Open(usize),
    Dismiss,
}

async fn next(inbox: &Receiver<Request>, card: Option<&Card>) -> Result<Action> {
    if let Some(card) = card {
        tokio::select! {
            biased;
            req=inbox.recv()=>Ok(Action::Speak(req?)),
            open=card.requests.recv()=>Ok(open.map(Action::Open).unwrap_or(Action::Dismiss)),
        }
    } else {
        Ok(Action::Speak(inbox.recv().await?))
    }
}

const UNAVAILABLE: &str = "The project selector is unavailable. No new request was sent.";
const CHECK_AGAIN: &str = "I couldn't confirm the current project sources. Ask for a fresh update.";
const RESOLVE_LIMIT: Duration = Duration::from_secs(150);
const NOT_SENT: &str = "Nothing was sent. Ask for a fresh update before making a new request.";
const UNCERTAIN: &str =
    "No new acceptance confirmed. Check the original inbox before asking again.";
const CHOOSE: &str =
    "Ask the user to name a project for a current update before requesting a follow-up.";
const STATUS_UNAVAILABLE: &str = "Could not verify the inbox result. Check the original inbox.";

async fn resolve(
    access: &Projects,
    t3: &mut T3,
    ui: &Sender<Approval>,
    intent: Intent,
    previous: Option<(ProjectChoice, ProjectAnswer)>,
    limit: Duration,
) -> (String, Option<Panel>) {
    // Each request owns this flag. A timeout during approval or source
    // validation is a known non-send. After a transport write is possible
    // the same timeout leaves delivery uncertain.
    let writing = matches!(intent, Intent::Queue(_));
    let status = matches!(intent, Intent::Status(_));
    let fallback = match &intent {
        Intent::Queue(_) => previous.as_ref().map(|(choice, _)| Panel::Receipt {
            name: choice.name.clone(),
            outcome: Receipt::DeliveryUnconfirmed,
        }),
        Intent::Status(choice) => Some(Panel::Receipt {
            name: choice.name.clone(),
            outcome: Receipt::StatusUnconfirmed,
        }),
        _ => None,
    };
    let mut dispatched = false;
    let result = time::timeout(
        limit,
        execute(access, t3, ui, intent, previous, &mut dispatched),
    )
    .await;
    match result {
        Ok(Ok(answer)) => answer,
        Ok(Err(e)) if e.is::<crate::t3::NotApproved>() => {
            ("No approval was given. Nothing was sent.".into(), None)
        }
        _ if dispatched => (UNCERTAIN.into(), fallback),
        _ if writing => (NOT_SENT.into(), None),
        _ if status => (STATUS_UNAVAILABLE.into(), fallback),
        _ => (CHECK_AGAIN.into(), None),
    }
}

async fn execute(
    access: &Projects,
    t3: &mut T3,
    ui: &Sender<Approval>,
    intent: Intent,
    previous: Option<(ProjectChoice, ProjectAnswer)>,
    dispatched: &mut bool,
) -> Result<(String, Option<Panel>)> {
    match intent {
        Intent::Clarify => Ok((CHOOSE.into(), None)),
        Intent::NoInbox => Ok((
            "This call has no assistant inbox connected. Nothing was sent.".into(),
            None,
        )),
        Intent::Read(choice) => {
            // answer() completes with a second branch and grant check. No
            // intervening await or cached selection before delivering speech.
            let answer = access.answer(&choice.handle).await?;
            let mut speech = answer.speech_json();
            crate::privacy::filter(&mut speech);
            // A locator is meaningful only to the pill, even if it is opaque.
            for item in speech["passages"]
                .as_array_mut()
                .context("Invalid sources")?
            {
                item.as_object_mut()
                    .context("Invalid passage")?
                    .remove("source_handle");
            }
            let panel =
                (!answer.local_sources().is_empty()).then_some(Panel::Sources(choice, answer));
            Ok((speech.to_string(), panel))
        }
        Intent::Status(choice) => {
            let address = access.authorized_mission(&choice.handle)?;
            let status = t3.project_status(&address).await?;
            ensure!(
                address == access.authorized_mission(&choice.handle)?,
                "Access changed"
            );
            let outcome = Receipt::status(&status);
            let result = json!({"project":choice.name,"inbox":status,
                "scope":"A recent inbox run for this mission. It cannot prove a real-world result. Unknown or multiple matches require checking the original inbox."});
            Ok((
                result.to_string(),
                Some(Panel::Receipt {
                    name: choice.name,
                    outcome,
                }),
            ))
        }
        Intent::Queue(message) => {
            let (choice, answer) = previous.context("Missing project")?;
            let list = answer.local_sources();
            let commit = &list.first().context("Missing source")?.commit;
            access.recheck(&answer).await?;
            let receipt = t3
                .queue_project(
                    &answer.mission_address(),
                    commit,
                    &message,
                    ui,
                    dispatched,
                    async {
                        access.recheck(&answer).await?;
                        Ok(())
                    },
                )
                .await?;
            let outcome = Receipt::delivery(&receipt);
            let message = json!({"project":choice.name,"inbox":receipt,
                "scope":"Accepted only. Check the result from the original inbox."});
            Ok((
                message.to_string(),
                Some(Panel::Receipt {
                    name: choice.name,
                    outcome,
                }),
            ))
        }
    }
}

async fn serve(
    mut t3: T3,
    access: &Projects,
    viewer: &Viewer,
    inbox: Receiver<Request>,
    replies: Sender<ProjectReply>,
    ui: Sender<Approval>,
    sources: Sender<Sources>,
) -> Result<()> {
    let inbox_enabled = t3.has_inbox();
    let mut card: Option<Card> = None;
    let mut pending = None;
    loop {
        let request = if let Some(job) = pending.take() {
            job
        } else {
            match next(&inbox, card.as_ref()).await? {
                Action::Speak(request) => request,
                Action::Dismiss => {
                    card = None;
                    continue;
                }
                Action::Open(i) => {
                    let active = card.as_ref().context("No source")?;
                    let result = tokio::select! {
                        biased;
                        job=inbox.recv()=>{pending=Some(job?); continue},
                        result=active.open(access,i,viewer)=>result,
                    };
                    let ok = result.is_ok();
                    let _ = active.responses.try_send(result.map_err(|_| ()));
                    if !ok {
                        card = None;
                    }
                    continue;
                }
            }
        };
        // Close the old card before waiting on a correction or showing an
        // approval. It cannot open a citation from the previous selection.
        let prior = card.take().and_then(Card::into_selection);
        let choices = access.list();
        ensure!(!choices.is_empty(), "Project access changed");
        let selected = prior.as_ref().map(|(c, _)| c.handle.as_str());
        let result = tokio::select! {
            biased;
            next=inbox.recv()=>{pending=Some(next?);continue},
            result=time::timeout(Duration::from_secs(45),classify(&request.text,&choices,selected,inbox_enabled))=>result,
        };
        let (message, new_card) = match result {
            Ok(Ok(intent)) => tokio::select! {
                biased;
                next=inbox.recv()=>{pending=Some(next?);continue},
                answer=resolve(access,&mut t3,&ui,intent,prior,RESOLVE_LIMIT)=>answer,
            },
            _ => (UNAVAILABLE.into(), None),
        };
        ensure!(!access.list().is_empty(), "Project access changed");
        if let Some(panel) = new_card {
            card = Some(Card::present(panel, &sources)?);
        }
        replies
            .try_send((request.id, message, card.as_ref().and_then(Card::cue)))
            .map_err(|_| anyhow::anyhow!("Voice disconnected"))?;
    }
}

pub async fn run(
    access: Projects,
    viewer: Viewer,
    inbox: Receiver<Request>,
    replies: Sender<ProjectReply>,
    ui: Sender<Approval>,
    sources: Sender<Sources>,
) -> Result<()> {
    // Revoking the local grant ends the complete call, including the Live
    // conversation that might otherwise retain already-spoken excerpts.
    let t3 = if env::var("COMPANION_T3").as_deref() == Ok("1") {
        T3::configured()
    } else {
        T3::default()
    };
    let revocation = async {
        loop {
            if access.list().is_empty() {
                break;
            }
            time::sleep(Duration::from_secs(2)).await;
        }
    };
    tokio::select! {
        biased;
        _=revocation=>bail!("Project access changed"),
        r=serve(t3,&access,&viewer,inbox,replies,ui,sources)=>r,
    }
}

#[cfg(test)]
pub(crate) fn test_receipt() -> (ReceiptCue, impl Sized, Sources) {
    let (ui, rx) = async_channel::bounded(1);
    let card = Card::present(
        Panel::Receipt {
            name: "Not spoken".into(),
            outcome: Receipt::AcceptedStarted,
        },
        &ui,
    )
    .unwrap();
    (card.cue().unwrap(), card, rx.try_recv().unwrap())
}

#[cfg(test)]
mod tests;
