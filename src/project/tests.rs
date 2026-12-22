use super::{
    ferries::{records, with_records},
    *,
};

fn mission(id: &str, status: &str, created: &str, body: &str) -> String {
    format!(
        "---\nschema: atelier.mission\nid: {id}\ntitle: 'Mission {id}: it''s a drill'\nstatus: {status}\nlabels:\n- status: open\ncreated_at: {created}\n---\n\n{body}"
    )
}

fn blue(files: Value) -> Projects {
    let mut all = records();
    all["blue"]["files"] = files;
    with_records(all).1
}

async fn read(projects: &Projects) -> Result<ProjectAnswer> {
    projects.answer(&projects.list()[1].handle).await
}

#[test]
fn a_project_list_is_just_repositories() {
    let parse = |list: &str| {
        Projects::new(list, Box::new(Https::new().unwrap()))
            .map(|p| p.list().into_iter().map(|c| c.name).collect::<Vec<_>>())
    };
    assert_eq!(
        parse("example/night-boat, example/lights\nother/night_boat").unwrap(),
        ["night boat", "lights", "other night boat"]
    );
    for bad in [
        "",
        " , ",
        "night-boat",
        "example/",
        "example/../x",
        "example/..",
        "https://github.com/example/lights",
        "/home/example/projects.json",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn the_newest_open_mission_is_read_and_the_others_are_named() {
    let path = |id: &str| format!(".atelier/missions/{id}/mission.md");
    let projects = blue(json!({
        path("sea-old1"): mission("sea-old1", "open", "2026-01-01T00:00:00Z", "## Outcome\n\nOld.\n"),
        path("sea-new1"): mission("sea-new1", "open", "2026-02-01T00:00:00Z", "## Outcome\n\nNew.\n"),
        path("sea-done"): mission("sea-done", "done", "2026-03-01T00:00:00Z", "## Result\n\nDone.\n"),
        path("sea-drop"): mission("sea-drop", "dropped", "2026-04-01T00:00:00Z", "## Result\n\nNo.\n"),
        ".atelier/missions/sea-bare/notes.md": "No mission file here.",
    }));
    let answer = read(&projects).await.unwrap();
    assert_eq!(
        answer.mission_address(),
        "atelier://sea/.atelier/missions/sea-new1/mission.md"
    );
    let speech = answer.speech_json();
    assert_eq!(speech["mission"], "Mission sea-new1: it's a drill");
    assert_eq!(
        speech["other_open_missions"],
        json!(["Mission sea-old1: it's a drill"])
    );
    assert_eq!(
        speech["passages"],
        json!([{"kind":"outcome","untrusted_excerpt":"New."}])
    );
}

#[tokio::test]
async fn without_an_open_mission_the_newest_finished_one_answers() {
    let path = |id: &str| format!(".atelier/missions/{id}/mission.md");
    let files = json!({
        path("sea-one1"): mission("sea-one1", "done", "2026-01-01T00:00:00Z", "## Result\n\nFirst.\n"),
        path("sea-two2"): mission("sea-two2", "done", "2026-02-01T00:00:00Z", "## Result\n\nSecond.\n"),
        path("sea-plan"): mission("sea-plan", "draft", "2026-03-01T00:00:00Z", "## Why\n\nLater.\n"),
    });
    let speech = read(&blue(files)).await.unwrap().speech_json();
    assert_eq!(speech["passages"][0]["untrusted_excerpt"], "Second.");
    assert!(read(&blue(json!({}))).await.is_err());
    let files = json!({
        path("sea-plan"): mission("sea-plan", "draft", "2026-03-01T00:00:00Z", "## Why\n\nLater.\n"),
    });
    let speech = read(&blue(files)).await.unwrap().speech_json();
    assert!(
        speech["mission_status"]
            .as_str()
            .unwrap()
            .starts_with("proposed")
    );
}

#[tokio::test]
async fn older_atelier_records_are_ranked_like_new_ones() {
    let path = |id: &str| format!(".atelier/missions/{id}/mission.md");
    let files = json!({
        path("sea-aaaa"): mission("sea-aaaa", "ready", "2026-03-01T00:00:00.258670300Z", "## Why\n\nLast.\n"),
        path("sea-bbbb"): mission("sea-bbbb", "open", "2026-03-01T00:00:00.258Z", "## Why\n\nFirst.\n"),
        path("sea-cccc"): mission("sea-cccc", "done", "2026-04-01T00:00:00Z", "## Why\n\nDone.\n"),
    });
    let speech = read(&blue(files)).await.unwrap().speech_json();
    assert_eq!(speech["passages"][0]["untrusted_excerpt"], "Last.");
    assert_eq!(
        speech["other_open_missions"],
        json!(["Mission sea-bbbb: it's a drill"])
    );
    assert!(
        speech["mission_status"]
            .as_str()
            .unwrap()
            .starts_with("open")
    );
}

#[tokio::test]
async fn an_unreadable_mission_is_an_error_not_an_older_answer() {
    let path = |id: &str| format!(".atelier/missions/{id}/mission.md");
    for broken in [
        "No front matter.\n",
        "---\ntitle: Never closed\n\n## Result\n\nstatus: done\n",
        "---\ntitle: No status\n---\n\n## Result\n\nDone.\n",
    ] {
        let files = json!({
            path("sea-old1"): mission("sea-old1", "open", "2026-01-01T00:00:00Z", "## Why\n\nOld.\n"),
            path("sea-new1"): broken,
        });
        assert!(read(&blue(files)).await.is_err(), "{broken}");
    }
    let files = json!({
        path("-sea"): mission("-sea", "open", "2026-01-01T00:00:00Z", "## Why\n\nOdd.\n"),
    });
    assert!(read(&blue(files)).await.is_err());
}

#[test]
fn sections_keep_their_line_drop_link_targets_and_say_when_they_are_cut() {
    let text = "# T\n\n## Result\n\nSee [the drill](../a.md#x) and [notes](b.md).\n- [ ] Two\n\n### Detail\nMore\n\n## Next\nNo\n";
    assert_eq!(
        section(text, "## Result").unwrap(),
        (
            5,
            "See the drill and notes.\n- [ ] Two\n\n### Detail\nMore".into()
        )
    );
    assert!(section(text, "## Why").is_none());
    assert!(section("## Why\n\n", "## Why").is_none());
    let long = format!("## Why\n{}", "éclair ".repeat(400));
    let (_, cut) = section(&long, "## Why").unwrap();
    assert!(cut.ends_with("éclair…") && cut.chars().count() <= EXCERPT_CHARS + 1);
}

#[tokio::test]
async fn a_moved_branch_stops_a_follow_up_and_an_outage_keeps_the_last_mission() {
    let (offline, projects) = with_records(records());
    let handle = projects.list()[1].handle.clone();
    let mut answer = projects.answer(&handle).await.unwrap();
    projects.recheck(&answer).await.unwrap();
    assert_eq!(
        projects.source_url(&answer, 0).unwrap(),
        format!(
            "https://github.com/example/Blue-Ferry/blob/{}/.atelier/missions/blue-ab12/mission.md?plain=1#L21",
            answer.revision
        )
    );
    answer.revision = "0".repeat(40);
    assert!(projects.recheck(&answer).await.is_err());
    offline.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(projects.answer(&handle).await.is_err());
    assert_eq!(
        projects.mission_address(&handle).await.unwrap(),
        answer.mission_address()
    );
}

// Reads the listed projects from GitHub without opening a call, a browser or a
// T3 thread.
#[tokio::test]
#[ignore = "contacts public GitHub for the projects in COMPANION_PROJECTS"]
async fn listed_projects_can_be_read() {
    let projects = Projects::from_env()
        .expect("Check COMPANION_PROJECTS")
        .expect("Set COMPANION_PROJECTS");
    for choice in projects.list() {
        let answer = projects.answer(&choice.handle).await.expect(&choice.name);
        assert!(!answer.passages.is_empty(), "{}", choice.name);
        projects.recheck(&answer).await.unwrap();
        eprintln!(
            "{}: {} ({}). First source: {}",
            choice.name,
            answer.title,
            answer.status,
            projects.source_url(&answer, 0).unwrap()
        );
    }
}
