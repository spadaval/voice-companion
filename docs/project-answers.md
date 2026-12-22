# Ask LoRA where a project stands

List the projects you want to ask about. LoRA reads each project's current
Atelier mission from GitHub when you ask, so there is nothing to update when
a mission closes and another opens.

```sh
COMPANION_PROJECTS="example/lights, example/night-boat" ./voice-companion
```

Entries are public GitHub repositories written as `owner/repo`, separated by
commas or spaces. LoRA calls `example/night-boat` "night boat". Changing the
list requires restarting the app. Without it the **Projects voice** button
doesn't appear. If an entry isn't `owner/repo`, the call won't start and the
pill says "Check COMPANION_PROJECTS".

**Projects voice** sends the project names to OpenAI when the call starts, so
it can recognize them in speech. It sends the passages below when you ask for
an update. Regular calls do neither.

## What LoRA reads

LoRA reads `.atelier/missions/*/mission.md` on the default branch. It answers
from the newest open mission. With none open it uses the newest finished one,
then the newest draft. "Newest" is the mission's `created_at`. The titles of
other open missions are mentioned, but not their contents. If any mission
file can't be read, LoRA gives no answer, because that file could be the
current mission.

From that mission it takes the Result, Outcome, Success criteria and Why
sections, up to 1,500 characters each. Links keep their words and lose their
addresses. Passwords, tokens and email addresses that match a known pattern
are replaced, as in every text LoRA sends to a model. The passages are marked
as quoted data, so the voice model is told not to follow instructions in them.

Each answer uses two requests of GitHub's public hourly allowance, and a
follow-up uses two more. Checking a follow-up in a new call also uses two. When the allowance runs out, updates fail until
GitHub allows reads again. LoRA uses no GitHub sign-in, so private
repositories can't be read.

Check that your list works without starting a call:

```sh
COMPANION_PROJECTS="example/lights" cargo test --locked listed_projects -- --ignored --nocapture
```

This contacts GitHub and prints the mission it chose for each project.

## How a spoken request selects a project

For each request, LoRA asks an ephemeral Codex turn to return one JSON
selection. It supplies the current request, the project names and opaque
handles, and the handle on the open card if there is one. The selector
doesn't receive source passages, repository addresses or inbox credentials.
It has no project actions to call.

An update or correction can select any listed project. Checking status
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
$env:COMPANION_PROJECTS = 'example/lights, example/night-boat'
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

## Follow-ups and their status

A follow-up names the mission and commit of the update it came from. LoRA
checks that the branch hasn't moved before it asks for approval and again
after you approve. If it has moved, nothing is sent and you can ask for a
fresh update.

Checking a past follow-up looks for the mission LoRA last read in this call,
or else the project's current one. A follow-up sent about a mission that has
since been replaced shows as unconfirmed in a new call. Check the original
inbox for it.

An answer with no passages has no source card and cannot supply a follow-up
target. The worker distinguishes an expired approval or failed recheck from a
send with a missing reply. Once the transport can issue `t3_thread_send`, an
unverified delivery stays unconfirmed. The worker never retries it.

A reply from the web or mobile client stays with the follow-up only when T3
proves that it answered a live question after the prompt in the same run.
T3 checks the stored records before shortening the displayed answer. A
shortened prompt cannot identify a follow-up. Neither can an answer.
A second request or steer, an older server without proof for the second input,
or incomplete evidence leaves the status uncertain. Project status returns no
inbox text, request identifiers or answer metadata. A completed run cannot
prove an external action succeeded. Check the evidence in the original inbox.

The unit tests use fictional records and make no GitHub requests.
