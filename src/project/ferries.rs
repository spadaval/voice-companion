//! Test-only public records. Nothing here contacts GitHub.
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Answers like GitHub for the fictional repositories, until `offline` is set.
struct Ferries {
    records: Value,
    offline: Arc<AtomicBool>,
}

impl Transport for Ferries {
    fn get(&self, url: Url, _: &'static str) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            ensure!(!self.offline.load(Ordering::SeqCst), "Offline");
            let path = url
                .path()
                .replace("Red-Ferry", "red")
                .replace("Blue-Ferry", "blue");
            let segments: Vec<_> = path[1..].split('/').collect();
            Ok(match (url.host_str().unwrap(), segments.as_slice()) {
                ("api.github.com", ["repos", "example", key, "commits", "HEAD"]) => {
                    self.records[*key]["commit"].as_str().map(String::from)
                }
                (
                    "api.github.com",
                    ["repos", "example", key, "contents", ".atelier", "missions"],
                ) => {
                    let commit = self.records[*key]["commit"].as_str().unwrap();
                    assert_eq!(url.query(), Some(&*format!("ref={commit}")));
                    let mut names: Vec<_> = self.records[*key]["files"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .filter_map(|path| {
                            path.strip_prefix(".atelier/missions/")?.split('/').next()
                        })
                        .collect();
                    names.dedup();
                    (!names.is_empty()).then(|| {
                        json!(
                            names
                                .iter()
                                .map(|n| json!({"name":n,"type":"dir"}))
                                .collect::<Vec<_>>()
                        )
                        .to_string()
                    })
                }
                ("raw.githubusercontent.com", ["example", key, sha, rest @ ..])
                    if *sha == "HEAD" || self.records[*key]["commit"] == *sha =>
                {
                    self.records[*key]["files"][rest.join("/")]
                        .as_str()
                        .map(String::from)
                }
                // GitHub hides a private repository.
                (_, ["example", "Private-Ferry", ..]) => None,
                _ => panic!("Unexpected fictional request: {url}"),
            })
        })
    }
}

pub(crate) fn records() -> Value {
    serde_json::from_str(include_str!("../../tests/ferries.json")).unwrap()
}

pub(crate) fn repository(name: &str) -> Value {
    json!({"title":"Any title","repositoryIdentity":{"provider":"github","owner":"example","name":name}})
}

pub(crate) async fn with_records(records: Value) -> (Arc<AtomicBool>, Projects) {
    let offline = Arc::new(AtomicBool::new(false));
    let transport = Ferries {
        records,
        offline: offline.clone(),
    };
    let listed = [
        json!({"title":"Notes","repositoryIdentity":null}),
        repository("Red-Ferry"),
        repository("Private-Ferry"),
        repository("Blue-Ferry"),
        repository("blue-ferry"),
    ];
    let projects = Projects::new(&listed, Box::new(transport)).await;
    (offline, projects.unwrap())
}
