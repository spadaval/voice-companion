# Authorize public project records

Choose the public Atelier mission that should answer a project question.
LoRA reads only that mission and the records you select. A completed or
dropped mission describes closed work. Check the date and the mission's
scope before using it as an update for the whole project. The pill shows
the exact remote commit and source line.

**Projects voice** sends all approved display names to OpenAI at call
setup so it can recognize them in speech. It sends the selected excerpts
when you ask for an update. Approve names and paragraphs you are willing to
share. The audio service cannot inspect your local notes or decide which
mission is authoritative. Changing or removing the file ends a running
project call after the client detects the change. This cannot retract
material already sent. Regular calls do not use these grants.

Create an owner-managed JSON file outside every Git checkout, then set
`COMPANION_PROJECTS` to its absolute path before starting LoRA. There is no grant
or project access by default. Removing the variable or changing or removing the
file revokes existing handles and answers. Changing a launch variable
requires restarting the app. Restart LoRA to load a replacement grant.

On Linux and macOS, use a regular file owned by the user running LoRA, with no
execute bits or group or other write bits. For example, an owner may keep it in
their configuration directory and use mode `0600`. Symlinks and hard links are
refused. On Windows, place a regular `.json` file beneath the current user's
trusted `USERPROFILE` directory, outside any checkout. UNC paths, device paths,
symlinks, junctions and other reparse points are refused. Windows trusts the
profile's normal user ACLs and the environment supplied by the local launcher;
it does not install an ACL manager or accept profile settings from a worker.
Keep that profile and launcher under the user's control.

The file contains selectors, not copies of source prose. Adapt these example
paths and headings to existing files in an existing public repository:

```json
{
  "version": 1,
  "projects": [
    {
      "key": "sample",
      "name": "Sample",
      "owner": "example",
      "repo": "sample",
      "branch": "main",
      "mission": ".atelier/missions/sample-ab12/mission.md",
      "standing": {
        "path": ".atelier/missions/sample-ab12/mission.md",
        "heading": "## Result",
        "paragraph": 1,
        "paragraphs": 1
      },
      "decision": {
        "path": ".atelier/missions/sample-ab12/decisions.md",
        "heading": "## Decision",
        "paragraph": 1,
        "paragraphs": 1
      },
      "evidence": {
        "path": "docs/checks.md",
        "heading": "## Verification",
        "paragraph": 1,
        "paragraphs": 1
      },
      "next": {
        "path": "docs/checks.md",
        "heading": "## Next",
        "paragraph": 1,
        "paragraphs": 1
      }
    }
  ]
}
```

`key` is the canonical Atelier project prefix. Mission IDs must have that prefix
and four lowercase letters or digits. Records require `schema: atelier.mission`,
`schema_version: 3`, a matching `id`, and `status: open`, `done`, or `dropped` in
simple YAML frontmatter. Recognized quoted scalar spellings also work. Legacy or
unknown schemas and statuses, duplicate fields, and explicit supersession are
refused. A change to the selected mission needs an explicit grant update; dates
and timestamps never choose a replacement.

`standing` must select the declared `mission.md`; `decision` must select its
adjacent `decisions.md`. Evidence and next steps must explicitly select Markdown
files in the same repository. Another mission's files are refused. An Atelier
issue path must use the same project prefix. The owner is responsible for
choosing the evidence and next step that actually support the reported mission.

Headings include their ATX Markdown prefix, such as `## Result`. Matching is
exact after ordinary Markdown heading whitespace and closing hashes are
normalized. Duplicate headings are ambiguous. Selectors choose direct paragraphs
before the next heading, with blank lines separating paragraphs. Paragraph
indices start at one; choose at most two paragraphs per role. Missing headings or
paragraphs fail the answer instead of falling back. Code blocks are not prose.
Use ASCII repository paths and short, simple display names. Unknown fields,
duplicate project keys or names, duplicate repositories, URLs, traversal paths,
credentials, commands, and endpoint overrides are refused before network reads.

Normal inline relative `.md` links in selected prose work, for example
`[checks](../README.md#checks)`. Speech retains the label and drops the locator.
Links never authorize or trigger a fetch: each evidence or next-step source
still needs its explicit selector. External, escaping, encoded or malformed
links are omitted. Suspicious lines containing locators, common credentials or
instructions are removed; a role with no safe excerpt is listed as omitted.
Filtering is conservative text minimization, not a guarantee that quoted prose
cannot contain hostile instructions. All excerpts remain labeled as untrusted
data, separate from application instructions.

Requests use unauthenticated HTTPS to `api.github.com` to resolve the named
branch, then `raw.githubusercontent.com` for exact files at that commit.
Redirects, proxies, ambient credentials, native certificate overrides, commands
and alternate hosts are unavailable. The grant is checked before and after
each request and at completion. LoRA checks the revision before reading,
at the end of the read, before opening a citation and on approval of a
follow-up. If the branch moves during a check, ask for a fresh answer.
A commit can change after the last check. GitHub's public API quota applies
even to reads. When it is exhausted, project updates and citation opens
must wait for GitHub to allow reads again.

Limits are eight projects, a 32 KiB grant, 96 KiB per Markdown source, 32 KiB per
revision response, 4,096 lines per source, two paragraphs per role, and 600
characters per excerpt. There are at most four unique source files and six
requests per answer. Connection timeout is two seconds, each request is bounded
to four seconds, and the overall answer or recheck has a twelve-second deadline.
There are no automatic retries.

## Check one grant before calling

With one project in the file and `COMPANION_PROJECTS` set, you can test the
branch, the four selected passages and the evidence link from a checkout.

```sh
COMPANION_CHECK_PUBLIC=1 cargo test --locked project::tests::authorized_public_sources -- --ignored --exact --nocapture
```

This contacts public GitHub. It reports a short revision and evidence line.
It does not start voice, open a browser, use an inbox or print excerpts.
Check the content of that line yourself. A passing read cannot establish
that a selected paragraph still represents the project's decision.

## How a spoken request selects a project

For each request, LoRA asks an ephemeral Codex turn to return one JSON
selection. It supplies the current request, the approved names and opaque
handles, and the handle on the open card if there is one. The selector
doesn't receive source passages, repository addresses or inbox credentials.
It has no project actions to call.

An update or correction can select any name in the grant. Checking status
requires a connected inbox. A follow-up proposal also requires an open
card and can name only that card's project. A failed turn, ordinary prose,
multiple answers or an invalid selection cannot start an action. Ask for
the update again if the source card is missing. Check the displayed
destination and outgoing message before choosing **Allow once**.

The voice service can ask again under a different ID after it receives a
result. Projects voice sends a request to the worker only after a new
timestamped word or number. A result clears any unused speech from that
operation, including conversation during approval. The first extra request
without fresh speech gets a spoken response on its own ID. An open receipt
can supply its fixed status once. Otherwise LoRA asks you to repeat a
change. Neither response calls a tool, accepts a prompt or resends work.
Dismissing a receipt, muting the microphone or interrupting the call
discards the reminder. The check stores no transcript.

Speech chunks and requests have no shared turn identifier. A late word
can count as new input, and a request arriving before its speech can be
missed. Check the project and exact text on the pill. If a correction
overlaps a reply or the wrong review stays open, choose **Deny** and say
the correction again. Only the native click can approve the displayed
request.

## Choose where to open sources

Select a source on the pill to open the revision and line on GitHub. To open
it in a connected T3 web client with the Atelier reader instead, set both
`COMPANION_ATELIER_ORIGIN` and `COMPANION_ATELIER_MACHINE`. Use the canonical
HTTPS origin of your trusted T3 web client or an HTTP loopback origin with
its port. The machine is its exact environment ID. The ID can contain ASCII
letters, digits, hyphens, underscores, dots, colons and tildes. Do not include
an application path, credentials, query or fragment. Quit and relaunch LoRA.

```powershell
$env:COMPANION_PROJECTS = Join-Path $env:USERPROFILE 'projects-voice.json'
$env:COMPANION_ATELIER_ORIGIN = 'http://127.0.0.1:3773'
$env:COMPANION_ATELIER_MACHINE = 'example-machine'
.\voice-companion.exe
```

Use the real origin and machine of your reader. This mode constructs a
`/desk?view=citation` link containing the machine, public project key,
Markdown address, revision and line. Browser history may keep those public
locators. The receiving T3 frontend needs citation support and an active
Library grant for this project. Choose **Open cited document** there.
A missing machine, different revision or missing grant blocks reading.
The link itself gives no access. It cannot open an unshared record or
activate a newer revision automatically.

## Native integration contract

`Projects::from_env()` returns no capability when the variable is absent.
`list()` returns only local opaque handles and safe display names, or an empty
list after revocation. `answer(handle)` reads the authorized sources.
The final step in `answer` checks the branch and local grant again. Deliver
`speech_json()` immediately or call `recheck(&answer)` after any intervening
wait. The call strips source handles before appending a spoken reply.
The JSON fields are `project`, `scope`, `mission_status`, `revision_status`,
`source_policy`, `passages`, and `omitted`. Each passage contains `kind`,
`source_handle`, and `untrusted_excerpt`.

`local_sources()` supplies native citation handles, canonical project keys,
roles, repository paths, commits, and one-based lines. `mission_address()` gives
the native follow-up source `atelier://<key>/.atelier/missions/<id>/mission.md`.
Keep both outside worker payloads. `open_source(&answer, handle)` rechecks the
grant and branch before returning a pinned GitHub line URL for local opening.
Worker-selected URLs, paths, repository keys and branches are never accepted.
Checking a past follow-up resolves its mission address from the current
local grant. A changed branch or a GitHub outage cannot hide the inbox
status. This check gives no source card or new authority to submit work.
The native pill instead shows a call-local receipt with the authorized display
name and fixed delivery or run-state labels. It copies no inbox text or IDs.
Its lifetime uses the same channels as source cards, closes on replacement or
call teardown, and never retains a selection for another write. Dismiss closes
it locally. Speech receives the same sanitized reply as before.
An answer with no publishable excerpts has no source card and cannot supply
a follow-up target. The worker distinguishes an expired approval or failed
recheck from a send with a missing reply. Once the transport can issue
`t3_thread_send`, an unverified delivery stays unconfirmed. The worker never
retries it. Public errors use fixed messages and omit configuration and source text.

A reply from the web or mobile client stays with the follow-up only when T3
proves that it answered a live question after the prompt in the same run.
T3 checks the stored records before shortening the displayed answer. A
shortened prompt cannot identify a follow-up. Neither can an answer.
A second request or steer, an older server without proof for the second input,
or incomplete evidence leaves the status uncertain. Project status returns no
inbox text, request identifiers or answer metadata. A completed run cannot
prove an external action succeeded. Check the evidence in the original inbox.

The module's unit tests inject synthetic transport and temporary grant files.
They make no GitHub requests and use no real projects, browser profiles,
credentials, or microphones.
