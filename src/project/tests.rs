use super::{
    ferries::{records, with_records},
    *,
};

fn mission(id: &str, status: &str, created: &str, body: &str) -> String {
    format!(
        "---\nschema: atelier.mission\nid: {id}\ntitle: 'Mission {id}: it''s a drill'\nstatus: {status}\nlabels:\n- status: open\ncreated_at: {created}\n---\n\n{body}"
    )
}

async fn blue(mut files: Value) -> Projects {
    let mut all = records();
    files[".atelier/config.toml"] = json!("slug = \"sea\"");
    all["blue"]["files"] = files;
    with_records(all).await.1
}

async fn read(projects: &Projects) -> Result<Value> {
    let args = json!({"name":"Blue-Ferry"});
    projects.invoke("project_read", &args, &mut vec![]).await
}

#[tokio::test]
async fn only_public_atelier_projects_from_t3_are_offered() -> Result<()> {
    let (_, projects) = with_records(records()).await;
    let list = projects
        .invoke("project_list", &json!({}), &mut vec![])
        .await?;
    assert_eq!(list, json!(["red ferry", "blue ferry"]));
    let args = json!({"name":"Private Ferry"});
    let unknown = projects.invoke("project_read", &args, &mut vec![]).await?;
    assert_eq!(unknown["projects"], list);
    Ok(())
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
    }))
    .await;
    let speech = read(&projects).await.unwrap();
    assert_eq!(speech["mission"], "Mission sea-new1: it's a drill");
    assert_eq!(
        speech["other_open_missions"],
        json!(["Mission sea-old1: it's a drill"])
    );
    assert_eq!(
        speech["passages"],
        json!([{"section":"Outcome","untrusted_excerpt":"New."}])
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
    let speech = read(&blue(files).await).await.unwrap();
    assert_eq!(speech["passages"][0]["untrusted_excerpt"], "Second.");
    assert!(read(&blue(json!({})).await).await.is_err());
    let files = json!({
        path("sea-plan"): mission("sea-plan", "draft", "2026-03-01T00:00:00Z", "## Why\n\nLater.\n"),
    });
    let speech = read(&blue(files).await).await.unwrap();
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
    let speech = read(&blue(files).await).await.unwrap();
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
        assert!(read(&blue(files).await).await.is_err(), "{broken}");
    }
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
async fn each_passage_links_to_the_commit_that_was_read() -> Result<()> {
    let (offline, projects) = with_records(records()).await;
    let mut links = vec![];
    let args = json!({"name":"blue ferry"});
    projects.invoke("project_read", &args, &mut links).await?;
    let commit = records()["blue"]["commit"].as_str().unwrap().to_owned();
    assert_eq!(
        links[0].url,
        format!(
            "https://github.com/example/Blue-Ferry/blob/{commit}/.atelier/missions/blue-ab12/mission.md?plain=1#L21"
        )
    );
    offline.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(read(&projects).await.is_err());
    Ok(())
}

// Reads real projects without opening a call, a browser or T3.
#[tokio::test]
#[ignore = "contacts public GitHub for the owner/repo names in LORA_TEST_PROJECTS"]
async fn listed_projects_can_be_read() -> Result<()> {
    let listed: Vec<_> = std::env::var("LORA_TEST_PROJECTS")?
        .split_whitespace()
        .map(|name| {
            let (owner, name) = name.split_once('/').expect("owner/repo");
            json!({"repositoryIdentity":{"provider":"github","owner":owner,"name":name}})
        })
        .collect();
    let projects = Projects::from_t3(&listed).await?;
    for entry in &projects.entries {
        let mut links = vec![];
        let args = json!({"name":entry.name});
        let answer = projects.invoke("project_read", &args, &mut links).await?;
        eprintln!("{}: {} {}", entry.name, answer["mission"], links[0].url);
    }
    Ok(())
}
