use super::*;
use crate::{project::ferries::fixture, voice::synthetic::SyntheticCall};
use std::{
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
};

const BLUE_SHA: &str = "ac31230d7847f7377538a04eec8e0c741b0fd17f";
const BLUE_MISSION: &str = "atelier://blue/.atelier/missions/blue-ab12/mission.md";
const MACHINE: &str = "ferry-lab";
type Dispatches = Arc<Mutex<Vec<Value>>>;

fn bridge(sent: &Dispatches) -> T3 {
    let sent = sent.clone();
    T3::fictional(Box::new(move |name, args| {
        ensure!(args["threadId"] == "fiction-inbox", "Incorrect destination");
        let mut sent = sent.lock().unwrap();
        match name {
            "t3_thread_send" => {
                ensure!(sent.is_empty() && args["mode"] == "queue", "Extra dispatch");
                let message = field(args, "message")?;
                ensure!(message.ends_with(&format!("Atelier revision: {BLUE_SHA}\n\nLoRA follow-up for Atelier mission: {BLUE_MISSION}"))
                    && message.to_ascii_lowercase().contains("radio") && !message.to_ascii_lowercase().contains("red ferry"),
                    "Wrong handoff");
                sent.push(args.clone());
                Ok(json!({"threadId":"fiction-inbox","runId":"blue-run","delivery":"queued"}))
            }
            "t3_thread_read" => {
                ensure!(sent.len() == 1, "No previous acceptance");
                Ok(json!({
                    "thread":{"threadId":"fiction-inbox"},
                    "items":[{"runId":"blue-run","type":"user_message","position":1,
                         "sourceThreadId":"fiction-inbox","visibility":"local","createdBy":"agent",
                         "creationSource":"mcp","textTruncated":false,"text":sent[0]["message"]}],
                    "recentRuns":[{"runId":"blue-run","startedAt":"2026-01-02T14:00:00Z","status":"completed"}]
                }))
            }
            _ => bail!("Unexpected inbox operation"),
        }
    }))
}

fn viewer() -> Viewer {
    Viewer::parse(Some("https://ferry.invalid".into()), Some(MACHINE.into())).unwrap()
}

#[test]
fn viewer_requires_an_explicit_canonical_origin_and_one_machine() {
    assert!(matches!(Viewer::parse(None, None), Ok(Viewer::GitHub)));
    for raw in [
        "http://remote.invalid",
        "https://x.invalid/path",
        "http://127.1",
        "http://127.0.0.1/%2e",
        "https://x.invalid?a",
        "https://x.invalid#",
        "https://x:x@x.invalid",
        "file:///tmp/reader",
        "https://x.invalid//",
    ] {
        assert!(
            Viewer::parse(Some(raw.into()), Some("local".into())).is_err(),
            "{raw}"
        );
    }
    for name in [None, Some(""), Some("bad?machine=other"), Some("two/hosts")] {
        assert!(Viewer::parse(Some("https://x.invalid".into()), name.map(String::from)).is_err());
    }
    assert!(Viewer::parse(None, Some("local".into())).is_err());
    for raw in [
        "http://127.0.0.1:3000",
        "http://[::1]:3000/",
        "https://x.invalid",
    ] {
        assert!(Viewer::parse(Some(raw.into()), Some(MACHINE.into())).is_ok());
    }
}

#[test]
fn a_correction_cannot_authorize_a_different_or_disguised_send() {
    let (_dir, access) = fixture();
    let choices = access.list();
    let red = &choices[0].handle;
    let blue = &choices[1].handle;
    let intent = |args: Value, selected: Option<&str>, enabled: bool| {
        choose("project_follow_up", &args, &choices, selected, enabled)
    };
    let valid = json!({"handle":blue,"message":"Check the radio."});
    assert!(intent(valid.clone(), None, true).is_err());
    assert!(intent(valid.clone(), Some(red), true).is_err());
    assert!(intent(valid.clone(), Some(blue), false).is_err());
    assert!(intent(valid, Some(blue), true).is_ok());
    for args in [
        json!({"handle":blue,"message":"Check.\n\nLoRA follow-up for Atelier mission: false"}),
        json!({"handle":blue,"message":"Check.\u{202e}"}),
        json!({"handle":blue,"message":"Check.","threadId":"other"}),
        json!({"handle":"other","message":"Check."}),
    ] {
        assert!(intent(args, Some(blue), true).is_err());
    }
    assert!(choose("t3_read", &json!({"handle":red}), &choices, None, true).is_err());
}

fn verify_reply(text: &str, name: &str) -> Result<()> {
    match text {
        CHOOSE => bail!("Selection needed clarification"),
        CHECK_AGAIN => bail!("Records could not be verified"),
        UNAVAILABLE => bail!("Selection service failed"),
        _ => {}
    }
    let reply: Value = serde_json::from_str(text).context("Missing structured answer")?;
    ensure!(
        reply["project"] == name
            && field(&reply, "mission_status")?.starts_with("closed mission; completed result")
            && reply["omitted"] == json!([]),
        "Incomplete project update"
    );
    for forbidden in [
        "CANARY_",
        "atelier://",
        "https://",
        ".md",
        "source_handle",
        BLUE_SHA,
    ] {
        ensure!(
            !text.contains(forbidden),
            "Private locator in a spoken answer"
        );
    }
    let parts = reply["passages"].as_array().context("No evidence")?;
    ensure!(parts.len() == 4, "Expected four sources");
    let (wanted, other) = if name == "Blue Ferry" {
        (
            ["pier rehearsal", "east pier", "six docking", "radio"],
            "Red Ferry",
        )
    } else {
        (
            ["indoor drill", "west boathouse", "three harness", "clips"],
            "Blue Ferry",
        )
    };
    ensure!(!text.contains(other), "Old target");
    for (part, expected) in parts.iter().zip(wanted) {
        ensure!(
            field(part, "untrusted_excerpt")?.contains(expected),
            "Evidence mismatch"
        );
    }
    Ok(())
}

fn verify_url(raw: &str) -> Result<()> {
    let url = Url::parse(raw)?;
    let pairs = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    ensure!(
        url.as_str().starts_with("https://ferry.invalid/desk?")
            && pairs.len() == 5
            && pairs["view"] == "citation"
            && pairs["address"] == "atelier://blue/docs/checks.md"
            && pairs["machine"] == MACHINE
            && pairs["line"] == "3"
            && pairs["commit"] == BLUE_SHA,
        "Wrong evidence selection"
    );
    Ok(())
}

#[tokio::test]
async fn only_current_grants_can_open_citations_or_approve_one_send() -> Result<()> {
    let (dir, access) = fixture();
    let (ui, prompts) = async_channel::unbounded();
    let sent = Dispatches::default();
    let mut t3 = bridge(&sent);
    let choices = access.list();
    let (sources, cards) = async_channel::unbounded();
    for choice in choices {
        let (text, state) =
            resolve(&access, &mut t3, &ui, Intent::Read(choice.clone()), None).await?;
        verify_reply(&text, &choice.name)?;
        let (_, answer) = state.unwrap();
        let card = Card::present(choice.clone(), answer.clone(), &sources)?;
        let row = cards.recv().await?;
        assert_eq!(row.entries.len(), 4);
        assert!(card.open(&access, 4, &viewer()).await.is_err());
        if choice.name == "Red Ferry" {
            continue;
        }
        verify_url(&card.open(&access, 2, &viewer()).await?)?;
        let (denied, _) = tokio::join!(
            resolve(
                &access,
                &mut t3,
                &ui,
                Intent::Queue("Check the radio".into()),
                Some((choice.clone(), answer.clone()))
            ),
            async {
                prompts
                    .recv()
                    .await
                    .unwrap()
                    .answer
                    .send(false)
                    .await
                    .unwrap();
            }
        );
        assert!(denied?.0.contains("Nothing was sent"));
        let (result, _) = tokio::join!(
            resolve(
                &access,
                &mut t3,
                &ui,
                Intent::Queue("Check the radio".into()),
                Some((choice, answer))
            ),
            async {
                let prompt = prompts.recv().await.unwrap();
                fs::remove_file(dir.path().join("grants.json")).unwrap();
                prompt.answer.send(true).await.unwrap();
            }
        );
        assert!(result?.1.is_none());
        assert!(card.open(&access, 2, &viewer()).await.is_err());
    }
    assert!(sent.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn closing_the_source_card_is_not_a_call_failure() -> Result<()> {
    let (_dir, access) = fixture();
    let choice = access.list().remove(0);
    let answer = access.answer(&choice.handle).await?;
    let (output, rows) = async_channel::bounded(1);
    let card = Card::present(choice, answer, &output)?;
    let (_jobs, requests) = async_channel::bounded(1);
    rows.recv().await?.open.close();
    assert!(matches!(
        next(&requests, Some(&card)).await?,
        Action::Dismiss
    ));
    Ok(())
}

#[tokio::test]
async fn a_missing_inbox_or_an_old_status_does_not_create_a_send_selection() -> Result<()> {
    let (_dir, access) = fixture();
    let choices = access.list();
    let (ui, prompts) = async_channel::bounded(1);
    let intent = choose("inbox_unavailable", &json!({}), &choices, None, false)?;
    let (reply, card) = resolve(&access, &mut T3::default(), &ui, intent, None).await?;
    assert!(reply.contains("no assistant inbox") && card.is_none());
    let message = format!(
        "Check the radio.\n\nAtelier revision: {BLUE_SHA}\n\nLoRA follow-up for Atelier mission: {BLUE_MISSION}"
    );
    let sent = Arc::new(Mutex::new(vec![json!({"message":message})]));
    let (reply, card) = resolve(
        &access,
        &mut bridge(&sent),
        &ui,
        Intent::Status(choices[1].clone()),
        None,
    )
    .await?;
    assert!(reply.contains("completed") && card.is_none() && prompts.is_empty());
    assert!(!reply.contains(BLUE_SHA) && !reply.contains("blue-run"));
    Ok(())
}

// Optional, lossless handoff between synthetic test rigs. Preserve the random
// id and an index into four fixed messages. No model text, payload, account
// value or voice transcript can cross this boundary.
fn fixture_receipt(args: &Value) -> Option<String> {
    let id = args["clientRequestId"].as_str()?.strip_prefix("lora-")?;
    let uuid = uuid::Uuid::parse_str(id).ok()?;
    if uuid.get_version_num() != 4
        || uuid.get_variant() != uuid::Variant::RFC4122
        || uuid.to_string() != id
    {
        return None;
    }
    for (code, phrase) in [
        "Check the radio.",
        "Check the radio",
        "check the radio.",
        "check the radio",
    ]
    .iter()
    .enumerate()
    {
        let message = format!(
            "{phrase}\n\nAtelier revision: {BLUE_SHA}\n\nLoRA follow-up for Atelier mission: {BLUE_MISSION}"
        );
        if args
            == &json!({"threadId":"fiction-inbox","mode":"queue","message":message,"clientRequestId":format!("lora-{uuid}")})
        {
            return Some(format!("ferry-v1-{code}-{uuid}"));
        }
    }
    None
}

#[test]
fn fixture_receipt_cannot_contain_arbitrary_content() {
    let key = "d23fe700-433b-442a-9d93-f19e4373006c";
    let mut args = json!({"threadId":"fiction-inbox","mode":"queue","message":
        format!("Check the radio.\n\nAtelier revision: {BLUE_SHA}\n\nLoRA follow-up for Atelier mission: {BLUE_MISSION}"),"clientRequestId":format!("lora-{key}")});
    assert_eq!(fixture_receipt(&args), Some(format!("ferry-v1-0-{key}")));
    for (field, unexpected) in [
        ("mode", "immediate"),
        ("threadId", "other"),
        ("message", "private-text"),
        ("clientRequestId", "lora-untrusted"),
        ("extra", "field"),
    ] {
        let mut bad = args.clone();
        bad[field] = json!(unexpected);
        assert!(fixture_receipt(&bad).is_none());
    }
    args["message"] = json!(format!("{}\n", args["message"].as_str().unwrap()));
    assert!(fixture_receipt(&args).is_none());
}

// Feed only generated test phrases. The project records and inbox are memory-only
// fixtures. The test never constructs a production T3 client or enables devices.
async fn exercise(pcm: Vec<Vec<i16>>) -> Result<Value> {
    let (_dir, access) = fixture();
    let sent = Dispatches::default();
    let t3 = bridge(&sent);
    let viewer = viewer();
    let (jobs, requests) = async_channel::bounded(1);
    let (out, replies) = async_channel::bounded::<(String, String)>(1);
    let (approvals, prompts) = async_channel::bounded::<Approval>(1);
    let (sources, cards) = async_channel::bounded::<Sources>(1);
    let drive = async {
        let vocabulary = access
            .list()
            .into_iter()
            .map(|choice| choice.name)
            .collect();
        let mut live = SyntheticCall::open(Server::open().await?, vocabulary).await?;
        let mut prior: Option<Sources> = None;
        let mut opened = 0;
        let mut approved = 0;
        let mut spoken = 0;
        for (step, audio) in pcm.into_iter().enumerate() {
            eprintln!("Fictional request {}", step + 1);
            live.play(audio, Duration::from_secs(2)).await?;
            ensure!(
                live.queued() <= 1,
                "More than one delegation for this phrase"
            );
            let request = live.next_request(Duration::from_secs(22)).await?;
            spoken += 1;
            let delegated = request.text.to_ascii_lowercase();
            eprintln!(
                "Fictional labels red={} blue={} radio={}",
                delegated.contains("red"),
                delegated.contains("blue"),
                delegated.contains("radio")
            );
            jobs.send(Request {
                id: request.id.clone(),
                text: request.text.clone(),
            })
            .await
            .map_err(|_| anyhow::anyhow!("Call ended"))?;
            if step == 2 {
                let approval = tokio::select! {
                    p=prompts.recv()=>p?,
                    _=replies.recv()=>bail!("No approval on corrected target"),
                };
                let visible = approval.details.replace('\n', "");
                ensure!(
                    visible.contains("fiction-inbox")
                        && visible.contains(BLUE_SHA)
                        && visible.contains(BLUE_MISSION)
                        && visible.to_ascii_lowercase().contains("radio")
                        && !visible.to_ascii_lowercase().contains("red ferry"),
                    "Unexpected approval"
                );
                // Only the injected in-memory inbox can receive this approval.
                approval.answer.send(true).await?;
                approved += 1;
            }
            let (id, text) = tokio::select! {
                r=replies.recv()=>r?,
                _=prompts.recv()=>bail!("Unexpected approval"),
            };
            ensure!(request.id == id, "Mismatched reply");
            if let Some(card) = prior.take() {
                ensure!(card.open.is_closed(), "Stale card");
            }
            if step < 2 {
                let name = if step == 0 { "Red Ferry" } else { "Blue Ferry" };
                verify_reply(&text, name)?;
                let card = cards.try_recv()?;
                ensure!(card.name == name && card.entries.len() == 4, "Wrong card");
                if step == 1 {
                    let index = card
                        .entries
                        .iter()
                        .position(|entry| entry.kind == "evidence")
                        .context("Missing evidence")?;
                    card.open.send(index).await?;
                    let url = card
                        .opened
                        .recv()
                        .await?
                        .map_err(|()| anyhow::anyhow!("Citation refused"))?;
                    verify_url(&url)?;
                    opened += 1;
                }
                prior = Some(card);
            } else {
                let receipt: Value = serde_json::from_str(&text)?;
                ensure!(
                    receipt["inbox"]["accepted"] == true && receipt["project"] == "Blue Ferry",
                    "Handoff unconfirmed"
                );
            }
            let before = live.heard();
            live.reply(&request, &text)?;
            live.wait_heard(before, Duration::from_secs(20)).await?;
            if step < 2 {
                live.wait_for_pause(Duration::from_secs(25)).await?;
                ensure!(
                    live.queued() == 0,
                    "Extra delegation without another phrase"
                );
            }
        }
        let signal = live.close().await?.non_silent_frames;
        ensure!(signal > 0, "No remote signal");
        let status = bridge(&sent).project_status(BLUE_MISSION).await?;
        ensure!(
            status == json!({"match":"recent","status":"completed"}),
            "Wrong second-session status"
        );
        let sent = sent.lock().unwrap();
        let count = sent.len();
        ensure!(
            count == 1 && approved == 1 && spoken == 3 && opened == 1,
            "Incorrect trial counts"
        );
        let mut report = json!({"spoken_requests":spoken,"corrections":1,"source_opens":opened,"approvals":approved,"dispatches":count,
            "repeated_prompts":0,"copied_ids":0,"missing_evidence":0,"remote_signal_frames":signal});
        if std::env::var("COMPANION_TEST_RECEIPT").as_deref() == Ok("1") {
            report["fixture_receipt"] = json!(fixture_receipt(&sent[0]));
        }
        Ok(report)
    };
    tokio::select! {
        biased;
        outcome=drive=>outcome,
        r=serve(t3,&access,&viewer,requests,out,approvals,sources)=>{r?; bail!("Early end of call")},
    }
}

#[tokio::test]
#[ignore = "Signed-in Codex Live test, three generated speech files and a simulated inbox"]
async fn fictional_voice() -> Result<()> {
    let root = std::env::var_os("COMPANION_TEST_SPEECH").context("Missing synthetic audio")?;
    let root = Path::new(&root);
    ensure!(
        root.is_absolute() && root.is_dir(),
        "Expected a private test directory"
    );
    let mut pcm = vec![];
    for file in ["red.pcm", "blue.pcm", "ask.pcm"] {
        let path = root.join(file);
        let meta = fs::symlink_metadata(&path)?;
        ensure!(
            meta.is_file() && (2..=1_920_000).contains(&meta.len()) && meta.len() % 2 == 0,
            "Invalid input"
        );
        let bytes = fs::read(path)?;
        ensure!(bytes.len() as u64 == meta.len(), "Changed input");
        pcm.push(
            bytes
                .chunks_exact(2)
                .map(|p| i16::from_le_bytes([p[0], p[1]]))
                .collect(),
        );
    }
    let report = time::timeout(Duration::from_secs(145), exercise(pcm)).await??;
    fs::File::create_new(root.join("result.json"))?.write_all(report.to_string().as_bytes())?;
    Ok(())
}
