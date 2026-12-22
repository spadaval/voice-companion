use super::*;
use crate::{project::ferries::fixture, voice::synthetic::SyntheticCall};
use std::{
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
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
    let (_offline, access) = fixture();
    let choices = access.list();
    let red = &choices[0].handle;
    let blue = &choices[1].handle;
    let intent = |args: Value, selected: Option<&str>, enabled: bool| {
        let mut proposal = args;
        proposal["name"] = json!("project_follow_up");
        choose(
            &json!({"intent":proposal}).to_string(),
            &choices,
            selected,
            enabled,
        )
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
    assert!(
        choose(
            &json!({"intent":{"name":"t3_read","handle":red}}).to_string(),
            &choices,
            None,
            true
        )
        .is_err()
    );
}

#[test]
fn the_selector_can_only_propose_a_follow_up_for_the_open_card() {
    let (_offline, access) = fixture();
    let choices = access.list();
    let blue = &choices[1].handle;
    for (selected, connected, expected) in [
        (
            None,
            false,
            vec!["project_answer", "clarify", "inbox_unavailable"],
        ),
        (
            None,
            true,
            vec!["project_answer", "clarify", "project_status"],
        ),
        (
            Some("unknown"),
            true,
            vec!["project_answer", "clarify", "project_status"],
        ),
        (
            Some(blue.as_str()),
            true,
            vec![
                "project_answer",
                "clarify",
                "project_status",
                "project_follow_up",
            ],
        ),
    ] {
        let schema = selection_schema(&choices, selected, connected);
        let items = schema["properties"]["intent"]["anyOf"].as_array().unwrap();
        let names = items
            .iter()
            .map(|v| v["properties"]["name"]["enum"][0].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, expected);
        for item in items {
            assert_eq!(item["additionalProperties"], false);
            if item["properties"]["name"]["enum"][0] == "project_follow_up" {
                assert_eq!(item["properties"]["handle"]["enum"], json!([blue]));
            }
        }
        assert_eq!(
            items[0]["properties"]["handle"]["enum"],
            json!([choices[0].handle, blue])
        );
        assert!(!schema.to_string().contains("Ferry"));
    }
}

#[test]
fn only_a_single_known_intent_can_leave_the_selector() {
    let (_offline, access) = fixture();
    let choices = access.list();
    let handle = &choices[1].handle;
    let select = |s: &str| choose(s, &choices, Some(handle), true);
    assert!(
        matches!(select(&json!({"intent":{"name":"project_answer","handle":handle}}).to_string()),Ok(Intent::Read(c)) if c.handle==*handle)
    );
    assert!(
        matches!(select(&json!({"intent":{"name":"project_status","handle":handle}}).to_string()),Ok(Intent::Status(c)) if c.handle==*handle)
    );
    assert!(matches!(
        select(r#"{"intent":{"name":"clarify"}}"#),
        Ok(Intent::Clarify)
    ));
    for malformed in [
        "A project update.",
        r#"{"intent":{"name":"clarify","message":"send"}}"#,
        r#"{"intent":{"name":"clarify","name":"project_answer"}}"#,
        r#"{"intent":{"name":"clarify"},"intent":{"name":"clarify"}}"#,
        r#"{"intent":{"name":"project_status","handle":"missing"}}"#,
        r#"{"intent":{"name":"inbox_unavailable"}}"#,
        r#"{"intent":{"name":"clarify"},"approved":true}"#,
    ] {
        assert!(select(malformed).is_err());
    }
    for message in [
        "".to_owned(),
        " ".to_owned(),
        "x".repeat(2049),
        "é".repeat(1025),
    ] {
        assert!(
            select(
                &json!({"intent":{"name":"project_follow_up","handle":handle,"message":message}})
                    .to_string()
            )
            .is_err()
        );
    }
}

#[test]
fn only_the_completed_selector_turn_can_supply_one_answer() -> Result<()> {
    let message = |thread, turn, phase| {
        json!({"method":"item/completed","params":{
        "threadId":thread,"turnId":turn,"item":{"type":"agentMessage","phase":phase,"text":"picked"}}})
    };
    let done = |id, status| json!({"method":"turn/completed","params":{"threadId":"s","turn":{"id":id,"status":status}}});
    let chosen = message("s", "t", "final_answer");
    let mut state = SelectionTurn::default();
    for e in [
        message("old", "t", "final_answer"),
        message("s", "old", "final_answer"),
        message("s", "t", "commentary"),
        chosen.clone(),
        done("old", "completed"),
    ] {
        assert!(state.observe(&e, "s", "t")?.is_none());
    }
    assert_eq!(
        state.observe(&done("t", "completed"), "s", "t")?.as_deref(),
        Some("picked")
    );
    assert!(state.observe(&done("t", "completed"), "s", "t").is_err());
    assert!(
        state
            .observe(
                &json!({"method":"item/tool/call","params":{"threadId":"s"}}),
                "s",
                "t"
            )
            .is_err()
    );
    for event in [
        chosen.clone(),
        done("t", "failed"),
        done("t", "interrupted"),
    ] {
        let mut pending = SelectionTurn::default();
        assert!(pending.observe(&chosen, "s", "t")?.is_none());
        assert!(pending.observe(&event, "s", "t").is_err());
    }
    Ok(())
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
            && field(&reply, "mission_status")?.starts_with("closed mission; completed result"),
        "Incomplete project update"
    );
    for forbidden in ["CANARY_", "atelier://", "https://", ".md", BLUE_SHA] {
        ensure!(
            !text.contains(forbidden),
            "Private locator in a spoken answer"
        );
    }
    let parts = reply["passages"].as_array().context("No evidence")?;
    ensure!(parts.len() == 2, "Expected two sources");
    let (wanted, other) = if name == "Blue Ferry" {
        (["pier rehearsal", "safe rehearsal"], "Red Ferry")
    } else {
        (["indoor drill", "safe rehearsal"], "Blue Ferry")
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
            && pairs["address"] == "atelier://blue/.atelier/missions/blue-ab12/mission.md"
            && pairs["machine"] == MACHINE
            && pairs["line"] == "21"
            && pairs["commit"] == BLUE_SHA,
        "Wrong evidence selection"
    );
    Ok(())
}

#[tokio::test]
async fn a_project_that_cannot_be_rechecked_after_approval_is_not_sent() -> Result<()> {
    let (offline, access) = fixture();
    let (ui, prompts) = async_channel::unbounded();
    let sent = Dispatches::default();
    let mut t3 = bridge(&sent);
    let choices = access.list();
    let (sources, cards) = async_channel::unbounded();
    for choice in choices {
        let (text, state) = resolve(
            &access,
            &mut t3,
            &ui,
            Intent::Read(choice.clone()),
            None,
            RESOLVE_LIMIT,
        )
        .await;
        verify_reply(&text, &choice.name)?;
        let (_, answer) = state.unwrap().into_selection().unwrap();
        let card = Card::present(Panel::Sources(choice.clone(), answer.clone()), &sources)?;
        let row = cards.recv().await?;
        assert_eq!(row.entries.len(), 2);
        assert!(card.open(&access, 2, &viewer()).is_err());
        if choice.name == "Red Ferry" {
            continue;
        }
        verify_url(&card.open(&access, 0, &viewer())?)?;
        let (denied, _) = tokio::join!(
            resolve(
                &access,
                &mut t3,
                &ui,
                Intent::Queue("Check the radio".into()),
                Some((choice.clone(), answer.clone())),
                RESOLVE_LIMIT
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
        let (speech, panel) = denied;
        assert!(speech.contains("Nothing was sent") && panel.is_none());
        let (result, _) = tokio::join!(
            resolve(
                &access,
                &mut t3,
                &ui,
                Intent::Queue("Check the radio".into()),
                Some((choice, answer)),
                RESOLVE_LIMIT
            ),
            async {
                let prompt = prompts.recv().await.unwrap();
                offline.store(true, Ordering::SeqCst);
                prompt.answer.send(true).await.unwrap();
            }
        );
        assert_eq!(result.0, NOT_SENT);
        assert!(result.1.is_none());
        // The citation is pinned to the commit that was read, so it still opens.
        verify_url(&card.open(&access, 0, &viewer())?)?;
    }
    assert!(sent.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn closing_the_source_card_is_not_a_call_failure() -> Result<()> {
    let (_offline, access) = fixture();
    let choice = access.list().remove(0);
    let answer = access.answer(&choice.handle).await?;
    let (output, rows) = async_channel::bounded(1);
    let card = Card::present(Panel::Sources(choice, answer), &output)?;
    let (_jobs, requests) = async_channel::bounded(1);
    rows.recv().await?.open.close();
    assert!(matches!(
        next(&requests, Some(&card)).await?,
        Action::Dismiss
    ));
    assert!(card.into_selection().is_none());
    Ok(())
}

#[tokio::test]
async fn a_spoken_receipt_requires_the_same_open_card() -> Result<()> {
    let (ui, rows) = async_channel::unbounded();
    for outcome in [
        Receipt::AcceptedQueued,
        Receipt::AcceptedStarted,
        Receipt::DeliveryUnconfirmed,
        Receipt::Completed,
        Receipt::StatusUnconfirmed,
    ] {
        let card = Card::present(
            Panel::Receipt {
                name: "Not spoken".into(),
                outcome,
            },
            &ui,
        )?;
        let row = rows.recv().await?;
        let message = card.cue().unwrap().speak().unwrap();
        assert!(message.contains(outcome.heading()) && message.contains(outcome.detail()));
        assert!(!message.contains(&row.name));
        let cue = card.cue().unwrap();
        row.open.close();
        assert!(cue.speak().is_none());
        assert!(card.into_selection().is_none());
    }
    let card = Card::present(
        Panel::Receipt {
            name: "Closed".into(),
            outcome: Receipt::Completed,
        },
        &ui,
    )?;
    let row = rows.recv().await?;
    let cue = card.cue().unwrap();
    drop(card);
    assert!(row.open.is_closed() && cue.speak().is_none());
    Ok(())
}

#[tokio::test]
async fn a_missing_inbox_or_an_old_status_does_not_create_a_send_selection() -> Result<()> {
    let (_offline, access) = fixture();
    let choices = access.list();
    let (ui, prompts) = async_channel::bounded(1);
    let intent = choose(
        r#"{"intent":{"name":"inbox_unavailable"}}"#,
        &choices,
        None,
        false,
    )?;
    let (reply, card) = resolve(
        &access,
        &mut T3::default(),
        &ui,
        intent,
        None,
        RESOLVE_LIMIT,
    )
    .await;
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
        RESOLVE_LIMIT,
    )
    .await;
    assert!(reply.contains("completed") && prompts.is_empty());
    assert!(matches!(
        card,
        Some(Panel::Receipt {
            outcome: Receipt::Completed,
            ..
        })
    ));
    assert!(!reply.contains(BLUE_SHA) && !reply.contains("blue-run"));
    Ok(())
}

#[test]
fn receipt_labels_cannot_copy_server_text_or_overclaim_delivery() {
    for (status, expected) in [
        ("running", Receipt::Running),
        ("waiting", Receipt::Waiting),
        ("completed", Receipt::Completed),
        ("failed", Receipt::Failed),
        ("cancelled", Receipt::Cancelled),
        ("interrupted", Receipt::Interrupted),
    ] {
        let receipt = Receipt::status(&json!({"match":"recent","status":status,"text":"CANARY"}));
        assert_eq!(receipt, expected);
        assert_eq!(receipt.heading(), format!("Recent run · {status}"));
        assert_eq!(
            receipt.detail(),
            "Run state only. Check the inbox for results."
        );
    }
    for value in [
        json!({}),
        json!({"match":"unknown","status":"completed"}),
        json!({"match":"recent","status":"CANARY"}),
        json!({"match":"recent","status":"queued"}),
    ] {
        assert_eq!(Receipt::status(&value), Receipt::StatusUnconfirmed);
    }
    assert_eq!(
        Receipt::status(&json!({"match":"multiple","text":"CANARY"})),
        Receipt::MultipleMatches
    );
    for value in [
        json!({}),
        json!({"accepted":false,"delivery":"queued"}),
        json!({"accepted":true,"delivery":"completed"}),
        json!({"accepted":true,"delivery":"CANARY"}),
    ] {
        assert_eq!(Receipt::delivery(&value), Receipt::DeliveryUnconfirmed);
    }
    assert_eq!(
        Receipt::delivery(&json!({"accepted":true,"delivery":"started"})),
        Receipt::AcceptedStarted
    );
}

#[tokio::test]
async fn a_mission_with_nothing_to_read_does_not_select_a_project_for_later_writes() -> Result<()> {
    let mut records = crate::project::ferries::records();
    let file = &mut records["blue"]["files"][".atelier/missions/blue-ab12/mission.md"];
    *file = json!(file.as_str().unwrap().replace("## ", "### "));
    let (_offline, access) = crate::project::ferries::with_records(records);
    let (ui, prompts) = async_channel::unbounded();
    let sent = Dispatches::default();
    let (text, card) = resolve(
        &access,
        &mut bridge(&sent),
        &ui,
        Intent::Read(access.list().remove(1)),
        None,
        RESOLVE_LIMIT,
    )
    .await;
    let reply: Value = serde_json::from_str(&text)?;
    assert_eq!(reply["passages"], json!([]));
    assert!(card.is_none() && prompts.is_empty() && sent.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn missing_approval_and_failed_preflight_confirm_that_nothing_was_sent() -> Result<()> {
    let (offline, access) = fixture();
    let choice = access.list().remove(1);
    let answer = access.answer(&choice.handle).await?;
    let sent = Dispatches::default();
    let mut t3 = bridge(&sent);
    let (ui, prompts) = async_channel::unbounded();
    // The synthetic preflight is ready on the first poll. Expire the request
    // with the approval still on screen, then try a late click.
    let (speech, panel) = resolve(
        &access,
        &mut t3,
        &ui,
        Intent::Queue("Check the radio.".into()),
        Some((choice.clone(), answer.clone())),
        Duration::ZERO,
    )
    .await;
    assert_eq!(speech, NOT_SENT);
    assert!(panel.is_none());
    let late = prompts.try_recv()?;
    assert!(late.answer.try_send(true).is_err());

    offline.store(true, Ordering::SeqCst);
    let (speech, panel) = resolve(
        &access,
        &mut t3,
        &ui,
        Intent::Queue("Check the radio.".into()),
        Some((choice, answer)),
        RESOLVE_LIMIT,
    )
    .await;
    assert_eq!(speech, NOT_SENT);
    assert!(panel.is_none() && prompts.is_empty() && sent.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn native_receipts_replace_sources_without_selecting_another_send_or_changing_speech()
-> Result<()> {
    let (_offline, access) = fixture();
    let choice = access.list().remove(1);
    let answer = access.answer(&choice.handle).await?;
    let (ui, prompts) = async_channel::unbounded();
    let (output, rows) = async_channel::unbounded();
    let source = Card::present(Panel::Sources(choice.clone(), answer), &output)?;
    let stale_source = rows.recv().await?;
    // This is the same consume-and-close operation used before classification.
    let previous = source.into_selection();
    assert!(stale_source.open.is_closed() && stale_source.opened.is_closed());
    let sent = Dispatches::default();
    let mut t3 = bridge(&sent);
    let (result, _) = tokio::join!(
        resolve(
            &access,
            &mut t3,
            &ui,
            Intent::Queue("Check the radio.".into()),
            previous,
            RESOLVE_LIMIT
        ),
        async {
            let prompt = prompts.recv().await.unwrap();
            // The native review wraps long tokens, including the SHA and mission URI.
            assert_eq!(
                prompt.details.replace('\n', ""),
                format!(
                    "Queue in the LoRA inbox \"fiction-inbox\"Check the radio.Atelier revision: {BLUE_SHA}LoRA follow-up for Atelier mission: {BLUE_MISSION}"
                )
            );
            prompt.answer.send(true).await.unwrap();
        }
    );
    let (speech, panel) = result;
    assert_eq!(
        serde_json::from_str::<Value>(&speech)?,
        json!({
            "project":"Blue Ferry", "inbox":{"accepted":true,"delivery":"queued"},
            "scope":"Accepted only. Check the result from the original inbox."
        })
    );
    let receipt = Card::present(panel.context("Missing receipt")?, &output)?;
    let accepted = rows.recv().await?;
    assert_eq!(accepted.name, "Blue Ferry");
    assert_eq!(accepted.receipt, Some(Receipt::AcceptedQueued));
    assert!(accepted.entries.is_empty());
    assert!(receipt.open(&access, 0, &viewer()).is_err());
    // Even before an old queued UI event is consumed, it loses its lifetime.
    let selected = receipt.into_selection();
    assert!(selected.is_none() && accepted.open.is_closed() && accepted.opened.is_closed());
    let new_write =
        json!({"intent":{"name":"project_follow_up","handle":choice.handle,"message":"Again"}});
    assert!(choose(&new_write.to_string(), &access.list(), None, true).is_err());
    assert!(
        !selection_schema(&access.list(), None, true)
            .to_string()
            .contains("project_follow_up")
    );

    // A fresh call does not need a prior selection to display verified status.
    let (speech, panel) = resolve(
        &access,
        &mut bridge(&sent),
        &ui,
        Intent::Status(choice),
        None,
        RESOLVE_LIMIT,
    )
    .await;
    assert_eq!(
        serde_json::from_str::<Value>(&speech)?,
        json!({
            "project":"Blue Ferry", "inbox":{"match":"recent","status":"completed"},
            "scope":"A recent inbox run for this mission. It cannot prove a real-world result. Unknown or multiple matches require checking the original inbox."
        })
    );
    let status = Card::present(panel.context("Missing status")?, &output)?;
    let completed = rows.recv().await?;
    assert_eq!(completed.receipt, Some(Receipt::Completed));
    assert!(completed.entries.is_empty() && prompts.is_empty());
    assert_eq!(sent.lock().unwrap().len(), 1);
    completed.open.close();
    let (_jobs, requests) = async_channel::bounded(1);
    assert!(matches!(
        next(&requests, Some(&status)).await?,
        Action::Dismiss
    ));
    drop(status);
    assert!(completed.opened.is_closed());
    Ok(())
}

#[tokio::test]
async fn a_lost_send_reply_shows_only_an_unconfirmed_receipt_and_is_never_retried() -> Result<()> {
    let (_offline, access) = fixture();
    let choice = access.list().remove(1);
    let answer = access.answer(&choice.handle).await?;
    let calls = Arc::new(Mutex::new(0));
    let count = calls.clone();
    let mut t3 = T3::fictional(Box::new(move |name, _| {
        assert_eq!(name, "t3_thread_send");
        *count.lock().unwrap() += 1;
        bail!("CANARY lost transport reply")
    }));
    let (ui, prompts) = async_channel::unbounded();
    let (result, _) = tokio::join!(
        resolve(
            &access,
            &mut t3,
            &ui,
            Intent::Queue("Check the radio.".into()),
            Some((choice, answer)),
            RESOLVE_LIMIT
        ),
        async {
            prompts
                .recv()
                .await
                .unwrap()
                .answer
                .send(true)
                .await
                .unwrap();
        }
    );
    let (speech, panel) = result;
    assert_eq!(speech, UNCERTAIN);
    let panel = panel.context("Missing unconfirmed receipt")?;
    assert!(matches!(
        &panel,
        Panel::Receipt {
            outcome: Receipt::DeliveryUnconfirmed,
            ..
        }
    ));
    assert!(panel.into_selection().is_none());
    assert_eq!(*calls.lock().unwrap(), 1);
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
    let (_offline, access) = fixture();
    let sent = Dispatches::default();
    let t3 = bridge(&sent);
    let viewer = viewer();
    let (jobs, requests) = async_channel::bounded(1);
    let (out, replies) = async_channel::bounded::<ProjectReply>(1);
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
            let (id, text, cue) = tokio::select! {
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
                ensure!(card.name == name && card.entries.len() == 2, "Wrong card");
                if step == 1 {
                    let index = card
                        .entries
                        .iter()
                        .position(|entry| entry.kind == "result")
                        .context("Missing result")?;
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
                let card = cards.try_recv()?;
                ensure!(
                    card.name == "Blue Ferry"
                        && card.entries.is_empty()
                        && card.receipt == Some(Receipt::AcceptedQueued),
                    "Missing native delivery receipt"
                );
                prior = Some(card);
            }
            let before = live.heard();
            live.reply(&request, &text, cue)?;
            live.wait_heard(before, Duration::from_secs(20)).await?;
            live.wait_for_pause(Duration::from_secs(25)).await?;
            ensure!(
                live.queued() == 0,
                "Extra delegation without another phrase"
            );
            ensure!(
                prior
                    .as_ref()
                    .is_some_and(|c| !c.open.is_closed() && !c.opened.is_closed()),
                "Project card disappeared after the reply"
            );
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
