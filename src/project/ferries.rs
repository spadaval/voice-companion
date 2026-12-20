//! Test-only public records. The same bytes and commits are served by a
//! disposable local Desk in the reader exercise. No outbound source fetches.
use super::*;

struct Ferries(Value);

impl Transport for Ferries {
    fn get(&self, url: Url, limit: usize) -> BoxFuture<'_, Result<Reply>> {
        Box::pin(async move {
            let segments: Vec<_> = url.path_segments().unwrap().collect();
            let body = match (url.host_str(), segments.as_slice()) {
                (Some("api.github.com"), ["repos", "example", key, "git","ref","heads", "main"]) => {
                    json!({"ref":"refs/heads/main","object":{"type":"commit","sha":self.0[*key]["commit"]}}).to_string()
                }
                (Some("raw.githubusercontent.com"), ["example", key, sha, rest @ ..])
                    if self.0[*key]["commit"] == *sha =>
                {
                    self.0[*key]["files"][rest.join("/")]
                        .as_str()
                        .unwrap()
                        .to_owned()
                }
                _ => panic!("Unexpected fictional request"),
            };
            assert!(body.len() <= limit);
            Ok(Reply {
                status: 200,
                body: body.into_bytes(),
            })
        })
    }
}

pub(crate) fn fixture() -> (tempfile::TempDir, Projects) {
    let records: Value = serde_json::from_str(include_str!("../../tests/ferries.json")).unwrap();
    with_records(records)
}

pub(crate) fn without_excerpts() -> (tempfile::TempDir, Projects) {
    let mut records: Value =
        serde_json::from_str(include_str!("../../tests/ferries.json")).unwrap();
    let files = &mut records["blue"]["files"];
    for (path, headings) in [
        (".atelier/missions/blue-ab12/mission.md", &["Result"][..]),
        (
            ".atelier/missions/blue-ab12/decisions.md",
            &["Decision"][..],
        ),
        ("docs/checks.md", &["Verification", "Next"][..]),
    ] {
        let mut body = files[path].as_str().unwrap().to_owned();
        for heading in headings {
            let start = format!("## {heading}\n\n");
            body = body.replace(&start, &format!("{start}See /omitted/ "));
        }
        files[path] = Value::String(body);
    }
    with_records(records)
}

fn with_records(records: Value) -> (tempfile::TempDir, Projects) {
    let mut grants = Vec::new();
    for key in ["red", "blue"] {
        let mission = format!(".atelier/missions/{key}-ab12/mission.md");
        let decisions = mission.replace("/mission.md", "/decisions.md");
        let select = |path: &str, heading: &str| {
            json!({
                "path":path,"heading":heading,"paragraph":1,"paragraphs":1
            })
        };
        grants.push(json!({
            "key":key, "name":records[key]["name"], "owner":"example", "repo":key, "branch":"main",
            "mission":mission,
            "standing":select(&mission,"## Result"),
            "decision":select(&decisions,"## Decision"),
            "evidence":select("docs/checks.md","## Verification"),
            "next":select("docs/checks.md","## Next")
        }));
    }
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let path = root.join("grants.json");
    fs::write(&path, json!({"version":1,"projects":grants}).to_string()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let origin = Origin {
        path,
        from_env: false,
        #[cfg(windows)]
        trusted_profile: root,
    };
    let snapshot = read_grant(&origin).unwrap();
    let entries = parse_grant(&snapshot.bytes).unwrap();
    let projects = Projects(Arc::new(Inner {
        origin,
        snapshot,
        entries,
        transport: Arc::new(Ferries(records)),
        instance: uuid::Uuid::new_v4().to_string(),
    }));
    (dir, projects)
}
