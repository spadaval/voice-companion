//! Reads where a project stands from its public Atelier records on GitHub.
//! T3 Code says which projects there are. Source text is data, never instructions.
use crate::jobs::{Link, field, spec};
use anyhow::{Context, Result, bail, ensure};
use futures_util::{StreamExt, TryStreamExt, future::BoxFuture, stream};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};
use url::Url;

const RESPONSE_BYTES: usize = 1024 * 1024;
const EXCERPT_CHARS: usize = 1500;
const OPERATION_TIMEOUT: Duration = Duration::from_secs(20);
/// The sections every Atelier mission shares, in the order they are spoken.
const SECTIONS: [&str; 4] = ["Result", "Outcome", "Success criteria", "Why"];

pub struct Projects {
    entries: Vec<Entry>,
    transport: Box<dyn Transport>,
}

struct Entry {
    name: String,
    owner: String,
    repo: String,
}

struct Mission {
    id: String,
    title: String,
    status: String,
    created: String,
    text: String,
}

impl Projects {
    /// Keeps the T3 projects that are public on GitHub and use Atelier. Nothing
    /// about the others is kept or passed on.
    pub async fn from_t3(projects: &[Value]) -> Result<Self> {
        Self::new(projects, Box::new(Https::new()?)).await
    }

    async fn new(projects: &[Value], transport: Box<dyn Transport>) -> Result<Self> {
        let mut entries: Vec<Entry> = vec![];
        for project in projects {
            let identity = &project["repositoryIdentity"];
            let (Some("github"), Some(owner), Some(repo)) = (
                identity["provider"].as_str(),
                identity["owner"].as_str(),
                identity["name"].as_str(),
            ) else {
                continue;
            };
            let known = |e: &Entry| {
                e.owner.eq_ignore_ascii_case(owner) && e.repo.eq_ignore_ascii_case(repo)
            };
            if !repo_part(owner) || !repo_part(repo) || entries.iter().any(known) {
                continue;
            }
            // Spoken names: "life-on-rails" is heard as "life on rails".
            let mut name = spoken(repo);
            if entries.iter().any(|e| e.name == name) {
                name = spoken(&format!("{owner} {repo}"));
            }
            entries.push(Entry {
                name,
                owner: owner.into(),
                repo: repo.into(),
            });
        }
        let client = &transport;
        let entries = tokio::time::timeout(
            OPERATION_TIMEOUT,
            stream::iter(entries)
                .map(|entry| async move {
                    let config = entry.raw("HEAD", &[".atelier", "config.toml"])?;
                    let found = client.get(config, "text/plain").await?.is_some();
                    anyhow::Ok(found.then_some(entry))
                })
                .buffered(8)
                .try_collect::<Vec<_>>(),
        )
        .await
        .context("GitHub took too long")??
        .into_iter()
        .flatten()
        .collect();
        Ok(Self { entries, transport })
    }

    pub fn specs() -> Vec<Value> {
        vec![
            spec(
                "project_list",
                "List the names of the user's software projects whose standing can be read.",
                &[],
            ),
            spec(
                "project_read",
                "Read where a software project stands, from its current mission. Takes a name from project_list.",
                &["name"],
            ),
        ]
    }

    pub async fn invoke(&self, name: &str, args: &Value, links: &mut Vec<Link>) -> Result<Value> {
        let names: Vec<_> = self.entries.iter().map(|e| &e.name).collect();
        match name {
            "project_list" => Ok(json!(names)),
            "project_read" => {
                let wanted = spoken(field(args, "name")?);
                let Some(entry) = self.entries.iter().find(|e| e.name == wanted) else {
                    return Ok(json!({"unknownProject":wanted,"projects":names}));
                };
                tokio::time::timeout(OPERATION_TIMEOUT, self.read(entry, links))
                    .await
                    .context("GitHub took too long")?
            }
            _ => bail!("Unknown operation"),
        }
    }

    async fn read(&self, entry: &Entry, links: &mut Vec<Link>) -> Result<Value> {
        let revision = self.revision(entry).await?;
        let missions = self.missions(entry, &revision).await?;
        let mission = current(&missions).context("This project has no Atelier mission")?;
        let path = format!(".atelier/missions/{}/mission.md", mission.id);
        let mut passages = vec![];
        for heading in SECTIONS {
            let Some((line, text)) = section(&mission.text, &format!("## {heading}")) else {
                continue;
            };
            let mut address = vec![&*entry.owner, &entry.repo, "blob", &revision];
            address.extend(path.split('/'));
            let mut url = github_url("github.com", &address)?;
            // GitHub only jumps to a line of a Markdown file in its plain view.
            url.set_query(Some("plain=1"));
            url.set_fragment(Some(&format!("L{line}")));
            links.push(Link {
                label: heading.into(),
                detail: format!("{} · {}", entry.name, mission.title),
                url: url.into(),
            });
            passages.push(json!({"section":heading,"untrusted_excerpt":text}));
        }
        Ok(json!({
            "project": entry.name,
            "scope": "The project's newest open Atelier mission, or its newest finished one when none is open. Other open missions are named but not read.",
            "mission": mission.title,
            "mission_status": match mission.status.as_str() {
                "open" => "open mission; the outcome and criteria are its goals, not finished work. Only a result says what has been done so far",
                "done" => "closed mission; completed result, not a current whole-project status",
                _ => "proposed mission; its plan is not agreed and work has not started",
            },
            "other_open_missions": missions
                .iter()
                .filter(|m| m.status == "open" && m.id != mission.id)
                .map(|m| &m.title)
                .collect::<Vec<_>>(),
            "passages": passages,
        }))
    }

    async fn revision(&self, entry: &Entry) -> Result<String> {
        let url = github_url(
            "api.github.com",
            &["repos", &entry.owner, &entry.repo, "commits", "HEAD"],
        )?;
        let body = self.transport.get(url, "application/vnd.github.sha");
        let sha = body.await?.context("Repository not found")?;
        ensure!(
            sha.len() == 40
                && sha
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
            "Invalid revision"
        );
        Ok(sha)
    }

    /// Every mission at one commit. Listing them costs one GitHub API call; the
    /// files come from the raw host, which the hourly API limit does not cover.
    async fn missions(&self, entry: &Entry, revision: &str) -> Result<Vec<Mission>> {
        let mut url = github_url(
            "api.github.com",
            &[
                "repos",
                &entry.owner,
                &entry.repo,
                "contents",
                ".atelier",
                "missions",
            ],
        )?;
        url.query_pairs_mut().append_pair("ref", revision);
        let list = self.transport.get(url, "application/vnd.github+json");
        let list = list
            .await?
            .context("This project has no Atelier missions")?;
        let list: Vec<Value> = serde_json::from_str(&list)?;
        let ids = list
            .iter()
            .filter(|item| item["type"] == "dir")
            .filter_map(|item| item["name"].as_str())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        // A file that fails to load or parse is an error: skipping it could
        // present an older mission as the current one.
        let missions: Vec<Option<Mission>> = stream::iter(ids)
            .map(|id| async move {
                let url = entry.raw(revision, &[".atelier", "missions", &id, "mission.md"])?;
                let text = self.transport.get(url, "text/plain").await?;
                text.map(|text| parse_mission(id, text)).transpose()
            })
            .buffered(8)
            .try_collect()
            .await?;
        Ok(missions.into_iter().flatten().collect())
    }
}

/// The newest open mission, else the newest finished one, else the newest plan.
fn current(missions: &[Mission]) -> Option<&Mission> {
    ["open", "done", "draft"].iter().find_map(|status| {
        missions
            .iter()
            .filter(|m| m.status == *status)
            // Precision varies between Atelier versions. Without the "Z", a
            // time with fewer digits sorts first, as it should.
            .max_by_key(|m| m.created.trim_end_matches('Z'))
    })
}

fn parse_mission(id: String, text: String) -> Result<Mission> {
    let mut fields = HashMap::new();
    let (front, _) = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .with_context(|| format!("Mission {id} has no front matter"))?;
    for line in front.lines() {
        if !line.starts_with([' ', '-'])
            && let Some((key, value)) = line.split_once(": ")
        {
            fields.insert(key, scalar(value));
        }
    }
    let status = fields
        .remove("status")
        .with_context(|| format!("Mission {id} has no status"))?;
    Ok(Mission {
        title: fields.remove("title").unwrap_or_else(|| id.clone()),
        // Atelier's older spelling of an open mission.
        status: if status == "ready" {
            "open".into()
        } else {
            status
        },
        created: fields.remove("created_at").unwrap_or_default(),
        id,
        text,
    })
}

fn scalar(text: &str) -> String {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else {
        serde_json::from_str(text).unwrap_or_else(|_| text.to_owned())
    }
}

/// A section's text up to the next heading of its level, and its first line's number.
fn section(text: &str, heading: &str) -> Option<(usize, String)> {
    let mut lines = text
        .lines()
        .enumerate()
        .skip_while(|(_, line)| line.trim_end() != heading)
        .skip(1)
        .skip_while(|(_, line)| line.trim().is_empty())
        .take_while(|(_, line)| !line.starts_with("## "))
        .peekable();
    let first = lines.peek()?.0 + 1;
    let body = lines
        .map(|(_, line)| link_labels(line))
        .collect::<Vec<_>>()
        .join("\n");
    let body = body.trim_end();
    let short = match body.char_indices().nth(EXCERPT_CHARS) {
        // End on a whole word and say that there is more.
        Some((end, _)) => {
            let end = body[..end].rfind(char::is_whitespace).unwrap_or(end);
            format!("{}…", &body[..end])
        }
        None => body.to_owned(),
    };
    Some((first, short))
}

/// Speech needs a link's words, not its address.
fn link_labels(line: &str) -> String {
    let mut result = String::new();
    let mut rest = line;
    while let Some((before, label, after)) = rest.split_once("](").and_then(|(left, right)| {
        let (before, label) = left.rsplit_once('[')?;
        Some((before, label, right.split_once(')')?.1))
    }) {
        result.push_str(before);
        result.push_str(label);
        rest = after;
    }
    result + rest
}

impl Entry {
    /// A file at a commit. The raw host has no hourly limit, unlike the API.
    fn raw(&self, revision: &str, path: &[&str]) -> Result<Url> {
        let mut segments = vec![&*self.owner, &self.repo, revision];
        segments.extend(path);
        github_url("raw.githubusercontent.com", &segments)
    }
}

fn spoken(name: &str) -> String {
    name.replace(['-', '_'], " ").to_lowercase()
}

fn repo_part(text: &str) -> bool {
    !matches!(text, "" | "." | "..")
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn github_url(host: &str, segments: &[&str]) -> Result<Url> {
    let mut url = Url::parse(&format!("https://{host}/"))?;
    match url.path_segments_mut() {
        Ok(mut path) => path.clear().extend(segments),
        Err(()) => bail!("Invalid address"),
    };
    Ok(url)
}

trait Transport: Send + Sync {
    /// The body as text, or nothing when the address does not exist.
    fn get(&self, url: Url, accept: &'static str) -> BoxFuture<'_, Result<Option<String>>>;
}

struct Https(reqwest::Client);

impl Https {
    fn new() -> Result<Self> {
        Ok(Self(
            reqwest::Client::builder()
                .use_rustls_tls()
                .https_only(true)
                .connect_timeout(Duration::from_secs(4))
                .timeout(Duration::from_secs(10))
                .user_agent("LoRA-public-project-source/3")
                .build()?,
        ))
    }
}

impl Transport for Https {
    fn get(&self, url: Url, accept: &'static str) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            let mut response = self.0.get(url).header("Accept", accept).send().await?;
            if response.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            // GitHub answers 403 or 429 once its hourly limit is used up.
            response.error_for_status_ref()?;
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                ensure!(
                    body.len() + chunk.len() <= RESPONSE_BYTES,
                    "Project file is too large"
                );
                body.extend_from_slice(&chunk);
            }
            Ok(Some(String::from_utf8(body)?))
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod ferries;
