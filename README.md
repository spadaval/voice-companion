# LoRA voice client

LoRA is the Life on Rails Assistant. Start a voice conversation from the
floating pill. Your microphone stays off until you start a call. During a
call OpenAI processes your speech and responses through the Codex CLI on
this computer. A new call starts with no transcript, previous selection
or personal notes. Optional connections let you inspect Chromium tabs,
send approved work to T3 Code and leave a follow-up in the same assistant
inbox you use elsewhere.

Choose **Projects voice** to ask where a public project stands and open its
sources alongside the call. This optional button appears after
[setting up project answers](docs/project-answers.md).

**Upgrading Voice Companion?** Follow [Upgrade and roll back](#upgrade-and-roll-back)
before replacing your current copy. The pill now says LoRA; the executable
name, application ID, macOS bundle name and signing process are unchanged.

## Install a native build

Sign in to GitHub, open **Actions → Native builds** in this repository and
choose a successful tag run for the version you want. Download the artifact
for your platform. Builds appear after a maintainer pushes the version tag;
there is no GitHub Release or automatic updater.

| Platform | Download | Contents after extraction |
| --- | --- | --- |
| Apple silicon | `voice-companion-macos-arm64.zip` | `Voice Companion.app` |
| Linux x64 | `voice-companion-linux-x86_64.tar.gz` | `voice-companion-linux-x86_64/` containing `voice-companion` and `README.md` |
| Windows x64 | `voice-companion-windows-x86_64.zip` | `voice-companion.exe` at the ZIP root |

Calls need the [Codex CLI](https://github.com/openai/codex#installing-and-running-codex-cli)
on the same OS and under the same user as the app. Run `codex login status`;
if needed, run `codex login` and choose ChatGPT. API-key accounts are rejected.
Linux was tested with CLI version 0.178.0. This client uses experimental
interfaces, so compatibility with other versions needs a call test.

### Apple silicon

Use macOS 14 or newer. Unzip the download and move **Voice Companion.app**
to a stable location, such as `~/Applications`, before opening it. The app
has no Dock icon; look for the floating pill at the top of the screen.

The bundle is ad hoc signed, without Apple notarization. If macOS blocks a
copy you trust, try opening it once, then use **System Settings → Privacy &
Security → Open Anyway**, following [Apple's instructions](https://support.apple.com/en-us/102445).
Updates may require microphone permission again. Startup was tested on an
M2 Air running macOS 26.5.2; physical microphone capture and playback remain
unverified.

If needed, install Codex with [Homebrew](https://formulae.brew.sh/cask/codex)
using `brew install --cask codex`. Finder launches also search
`/opt/homebrew/bin` and `/usr/local/bin`. For a custom CLI location, quit the
app and launch it from its directory with the following command.

```sh
command -v codex && open --env "PATH=$PATH" --env "COMPANION_CODEX=$(command -v codex)" "Voice Companion.app"
```

### Windows x64

Windows builds are unsigned and experimental. Extract the ZIP to a stable
folder before running it. Windows may warn about an unknown publisher;
only allow the copy if you trust its source. No administrator install is
needed.

Install the native Windows Codex CLI using the link above. A WSL-only
install is not sufficient. If `codex` resolves to an npm `codex.cmd`
wrapper, locate its bundled native `codex.exe` and use that executable.
In PowerShell, from the extracted folder:

```powershell
$env:COMPANION_CODEX = (Get-Command codex.exe -ErrorAction Stop).Source
& $env:COMPANION_CODEX login status
.\voice-companion.exe
```

If signed out, run `& $env:COMPANION_CODEX login` and choose ChatGPT. If
`codex.exe` is elsewhere, set `COMPANION_CODEX` to its full path instead.
Keep that setting in the terminal or launcher used to start the app.

### Linux x64

The unsigned Linux build is made on Ubuntu 24.04; other distributions are
unverified. Use an X11 desktop with PulseAudio or PipeWire's PulseAudio
service and a working Vulkan driver. From the download directory:

```sh
tar xzf voice-companion-linux-x86_64.tar.gz
cd voice-companion-linux-x86_64
codex login status
./voice-companion
```

The tar archive preserves the executable permission. If startup reports a
missing shared library, `ldd ./voice-companion` identifies missing runtime
libraries. `scripts/linux-deps` is for build hosts, not a client installer.

### Check sign-in and devices

1. Check `codex login status` in the same environment used to launch the
   app. On Windows, use the native executable as shown above.
2. Choose **Start voice** and grant microphone access if prompted. On a
   Mac, check [Privacy & Security → Microphone](https://support.apple.com/guide/mac-help/control-access-to-the-microphone-on-mac-mchla1b1e1fe/mac)
   for **Voice Companion**. On Windows, check [Settings → Privacy & security → Microphone](https://support.microsoft.com/en-us/windows/privacy/turn-on-app-permissions-for-your-microphone-in-windows)
   and enable microphone access for desktop apps. On Linux, check your
   desktop sound settings and the app's capture/playback routing.
3. Wait for **Listening**, ask it to count to twenty and confirm that it
   hears you and plays a response through the intended speaker. Toggle
   microphone and speaker mute, unmute, then test **Interrupt**.
4. Choose **End call** and check that the app releases both devices. Start
   another call, then end it and choose **×** to quit. A floating pill alone
   does not verify voice or sign-in.

### Upgrade and roll back

1. End the call and quit the old app with **×**. Extract the new download
   into a separate folder.
2. Before replacing anything, copy your current installation into a
   backup folder labeled with its version. On macOS, use Finder to copy
   the entire **Voice Companion.app** bundle; on Windows and Linux, keep
   the entire extracted folder. Keep the backup outside the location you
   will replace.
3. Put the new executable or entire Mac bundle at the previous location.
   Keep your launcher, `COMPANION_*` settings, any `CODEX_HOME` override,
   Codex login/configuration, `companion_t3` registration and dedicated
   Chromium profile. There is no profile migration or new LoRA login.
   Do not delete or reinitialize the Codex or browser profile.
   If `COMPANION_PROJECTS` holds a file path, replace it with a list of
   repositories, as described in [Ask LoRA where a project
   stands](docs/project-answers.md). The file is no longer used.
4. Repeat the sign-in and device checks above, including microphone
   permission on macOS, and the optional T3 check below if you use it.
   Keep the backup until these checks pass.

To roll back, end the call, quit the new app and move it aside. Restore
the saved executable/folder or entire Mac bundle to its original location
and relaunch it with the same settings. Repeat the device check; an ad hoc
signed Mac copy may need permission again. This restores the client only;
it cannot undo work already accepted by T3 or browser actions.

## Using the companion

If Codex isn't on PATH, set `COMPANION_CODEX` to the absolute path of the CLI executable. If the CLI is signed out, run `codex login` and choose ChatGPT.

By default the app opens WebRTC device zero for each direction. That matched the system defaults on PulseAudio here. On machines with multiple devices, set `COMPANION_MIC` and `COMPANION_SPEAKER` to exact WebRTC device names to pin them. A missing or ambiguous name fails setup. Verify the selected mic before using the companion around private conversations.

Choose **Start voice** and ask it to count to twenty. Drag the left side to move the pill where the window manager supports it. Hover over each circular control to see its action.

- **Microphone** toggles capture. **Speaker** toggles playback. Both settings carry over until you quit.
- **Interrupt** (pause bars) silences playback locally and asks Live to abandon the reply. You can speak again in the same conversation. Playback follows your speaker setting when Live transcribes speech that starts after it acknowledges the stop. If muted, unmute the mic first.
- A stop request is best effort. **Local stop only** means the request failed or the acknowledgment lacked timing data. Press **Resume audio** (play triangle) to restore your speaker setting in that call. Live may still generate audio while the speaker is silent.
- **Reset · new chat** (circular arrow) drops the connection and starts a fresh conversation. Wait for Listening before speaking.
- **End call** releases both devices. **×** cancels setup while connecting and quits while idle.
- Muting either device keeps the session open. End the call to stop using it. Custom-client billing and the resolved model are unverified.

The colored bars reflect activity inferred from transcript events. They are not a volume meter. The companion stores no audio or transcripts. Codex still loads the local CLI configuration, which may start configured services. Codex and OpenAI have their own data handling. The companion requests GPT-Live 1.2 via the experimental Codex v3 interface. It closes its own short-lived read-only app-server after signaling, before applying the WebRTC answer. This prevents that helper from starting its own turns. A CLI change could break this behavior. The app does not stop existing Codex or T3 sessions.

## Connect tools

Tool access is optional. Start the app from a terminal after choosing the services to connect. Quit any running copy first. On Linux run `./voice-companion` from that terminal. On macOS use `open --env COMPANION_CDP_PORT=9222 --env COMPANION_T3=1 "Voice Companion.app"` with just the options you want. In Windows PowerShell, set `$env:COMPANION_CDP_PORT = "9222"` or `$env:COMPANION_T3 = "1"` as needed before running `.\voice-companion.exe`.

### Ask about a project

Quit any open copy and relaunch with `COMPANION_PROJECTS` set to
[the public repositories you want to ask about](docs/project-answers.md),
such as `example/lights, example/night-boat`. Choose **Projects voice**. Try
“Where does Night Boat stand?” Correct a mistaken target by naming the
project again. The pill replaces its source card. Select **Result** or
another source to open the exact line. The default reader is GitHub. An
optional T3 reader checks your own sharing grants again when you open it.

A project call has no browser tools or general thread search. It sends your
speech, the project names and the current mission's main sections to OpenAI.
It cannot inspect an uncommitted draft. An answer covers the named mission.
Confirm a deployment from its supporting evidence.

To request work, first [connect the assistant inbox](#leave-a-follow-up-for-lora).
Ask for a specific follow-up after the update. Read the proposed text, mission
and revision in the pill. Use **Allow once** or **Deny**. A spoken yes cannot
send it. A later project call can check the inbox status for that mission.
If the update has no usable sources, it cannot start a follow-up. An expired
approval or a failed source check leaves the request unsent.

After an accepted send, the pill shows the project and **Accepted · queued**
or **Accepted · started**. This confirms delivery only. Asking about a past
follow-up shows its verified recent run state, such as **Recent run · completed**.
Check the original evidence for the task's real-world result. If delivery or status is
unconfirmed, check the original inbox. The app never retries a send.

Use **Dismiss** to hide the receipt. A repeated request without fresh
speech can read back the visible status once. It leaves the card open and
sends nothing. If the app misses a correction, deny any outstanding request
and repeat the correction. A new request, reset or ended call clears the card. Request a fresh project update before
proposing another send. It still needs **Allow once**.

### Chromium

Start Chromium or Chrome with a dedicated profile and loopback debugging. For example, on Linux run

```sh
google-chrome --user-data-dir="$HOME/.voice-browser" --remote-debugging-address=127.0.0.1 --remote-debugging-port=9222 &
export COMPANION_CDP_PORT=9222
```

On a Mac use `open -na "Google Chrome" --args --user-data-dir="$HOME/.voice-browser" --remote-debugging-address=127.0.0.1 --remote-debugging-port=9222`. Open only tabs you want to share. The port gives other local programs control of this browser. Never forward it or expose it on the network. Quit the dedicated browser to disconnect.

The companion can list HTTP and HTTPS tabs, focus one, and read up to 6,000 characters and 60 controls from its main document. It brings the tab forward and highlights controls before interaction. You can approve one viewport screenshot, navigation, click or text insertion at a time. It never streams video. After navigation or a disconnect, ask it to list and select again. Cross-origin frames, custom widgets and password entry aren't supported.

### T3 Code

Use the external MCP URL from T3 Code's sharing settings or `t3 mcp url`. In a terminal with the same Codex login as the app, register a dedicated server named `companion_t3`. Replace the example URL with your own HTTPS or localhost endpoint.

```sh
codex mcp add companion_t3 --url https://example.org/mcp
codex mcp login companion_t3
```

Enable the connection when launching: `export COMPANION_T3=1` on Linux,
`open --env COMPANION_T3=1 "Voice Companion.app"` from the app’s folder on macOS, or
`$env:COMPANION_T3 = "1"` in Windows PowerShell. Keep an existing
`companion_t3` registration when upgrading. On macOS, pass each extra setting such as `COMPANION_CODEX` or `COMPANION_T3_INBOX` with its own `--env` in the same `open` command.

Choose read-only access to search and check status. Sending work also requires permission to start or steer threads. Registration is part of your Codex configuration and may make this server available to other Codex sessions. Remove it with `codex mcp remove companion_t3` when no longer needed.

**Optional connection check:** In a call, ask it to find a disposable T3
test thread and check its status. Confirm the selected destination. If
your account permits sending work, request a harmless test message, inspect
the displayed destination and exact text, then choose **Deny**. Check in
T3 that no new turn was created. This tests read access and local approval
without sending work. Use **Allow once** only for a request you intend to
send; verify acceptance and the result in T3 separately.

Try “Find the failed build tab”, “No, the other one”, then “Ask the CI thread to investigate that failure.” Check the destination and message in the expanded pill. **Deny** dismisses it. **Allow once** sends just that request. A new T3 thread starts in supervised mode. An existing thread keeps its own permissions. A send can steer current work or queue a turn. The companion follows the returned run and reports completion or a request for input. You can also ask it to monitor an existing active thread.

### Leave a follow-up for LoRA

With the T3 connection enabled, set `COMPANION_T3_INBOX` to the ID of
your existing private assistant thread. In a Life on Rails setup use the
same destination as `LOR_CHANNEL_THREAD`. Supply just the ID. Do not
copy the server's env file. Leave the variable unset to omit these
tools. Changing it requires restarting the client. While configured,
the inbox is excluded from thread lists, search, reads, watches and ordinary
sends. The client also drops inherited inbox messages when reading a fork.

1. Ask LoRA to find the T3 thread about the radio. Correct the selection
   if needed. Selecting a thread can be done without reading its messages.
2. Say “Leave a follow-up in my assistant inbox to repeat the test at
   five degrees.” Check the source, destination and exact text in the
   pill. Deny a wrong request. A correction needs a new approval.
3. **Allow once** queues the displayed message and its source thread ID
   in the configured inbox. A busy thread gets a queued turn. An accepted
   handoff lives in T3 and survives hangup. Closing the client before
   acceptance is uncertain. Check T3 before asking again.
4. In a new call, select the source again and ask for the follow-up's
   status. The client checks up to 50 recent inbox messages and 50 runs
   locally. It returns only the matching run ID and status to the worker.
   T3 can split that window into several pages. Queued work may have no
   visible message until it starts. A queued run, a cut-off incoming MCP
   message, multiple matches or missing evidence can leave the result
   uncertain. The same applies to rolled-back or never-started work and
   runs with multiple requests or steers. A local answer to a live question
   can stay with its original request when T3 explicitly proves that it is
   an answer after that prompt in the same run. Older servers without this
   proof remain uncertain when a run has a second input. A reference can
   identify a recent matching prompt. It cannot prove who wrote it. Check
   the original inbox in T3.
   A completed run alone cannot establish that an external action succeeded.

The voice client never resends an uncertain handoff. Asking again and
approving again creates another request. The client keeps no local
outbox, reminder database or call history. The source reference is plain
text and cannot grant access or authorize another action.

### Privacy and call lifetime

A call opens a separate, ephemeral Codex worker requesting `gpt-6.1-terra` with low reasoning. It uses your ChatGPT login and no direct Responses API client. A separate Codex connection handles MCP authentication and calls without starting a model turn. The native app owns the current tab, thread, pending action and monitored run. It only accepts one browser or T3 write per delegation.

Enabling a connection allows reads during a call without further prompts. Tab titles and origins, visible text, control labels, approved screenshots, project and thread names, recent messages and tool results may go to OpenAI. The app masks some common credential patterns in text, but it cannot reliably identify private data. Review what is open before you connect. Keep sensitive accounts, secrets and private conversations out of the connected profile and workspace. Content on a page or in a thread can try to influence the assistant. Review each action carefully, including any text it would send.

**Interrupt** affects speech. It leaves approvals and work alone. Ask for the result if you stopped its announcement. Drag the pill up by its left edge if a prompt extends below the screen. A new request supersedes the previous local turn or status watch and dismisses any unanswered prompt. Projects voice requires new speech between requests. Already dispatched work may continue. Reset, hangup and lost calls discard local context. Retry starts a fresh call. The app never automatically repeats an uncertain write. Ask for status before resending.

## Build from source

Use stable Rust (tested with 1.100.1). GPUI and WebRTC require a native toolchain. The WebRTC build fetches a prebuilt library. Use a build machine for a cold build.

On a fresh Ubuntu 24.04 build host, review and run `./scripts/linux-deps` to add the LLVM apt source and install the native build dependencies. Then run

```sh
export CC=clang-21 CXX=clang++-21
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The executable is under `target/debug/`. Linux uses X11. Native Wayland positioning, real microphone echo, audio device changes, reconnects and long calls have not been verified.

### Build on a Mac

Install stable Rust and the Apple Command Line Tools. Run `./scripts/bundle-mac` on Apple silicon. It runs the unit tests, builds the native executable, adds the microphone usage description, signs the local development bundle and verifies its signature. The app and `voice-companion-macos-arm64.zip` are in `target/` unless you set `CARGO_TARGET_DIR`. GPUI compiles Metal shaders at runtime. No CLI or account credentials are included in the archive. Intel Mac builds are untested.

### Build on Windows

Use stable Rust with the Visual Studio C++ build tools and Windows SDK. Run the following in PowerShell from the repository root. The Cargo target settings match the static MSVC runtime used by WebRTC.

```powershell
$env:CARGO_BUILD_TARGET = "x86_64-pc-windows-msvc"
cargo test --locked
cargo build --locked
```

The executable is under `target/x86_64-pc-windows-msvc/debug/`.

## Live regression test

`./tests/live-linux /absolute/path/to/voice-companion` uses the signed-in account for two short calls. It needs Xvfb, xauth, xdotool, Python 3, espeak-ng, PulseAudio and its utilities. It creates a private display and a private audio server with synthetic input and a separate output monitor. It checks idle, actual capture and playback stream changes, incoming audio energy, speaker suppression during Interrupt, audible follow-up with the same microphone stream, replacement of both streams on Reset, hangup and exit. It does not evaluate speech accuracy or physical devices.

### Test the tools

With Google Chrome, Python 3 and a signed-in Codex CLI, run the following on a Linux build host. This uses ChatGPT allowance.

```sh
python3 tests/fixture.py cargo test --locked fixture_tools -- --ignored
```

The fixture creates a disposable headless Chromium profile with two local build pages and a simulated T3 MCP server. It tests the actual Codex worker, CDP reads, typing, clicking, screenshots, navigation, selection corrections, launch, send and run monitoring. The fixture gives both the MCP prompt and the assistant reply an agent author. Only the `assistant_message` item for the requested run should supply the result.

In a separate signed-in Linux exercise with synthetic audio and a simulated T3 inbox, a spoken correction replaced the pending source before approval. One click queued one follow-up. After hangup a second call rediscovered the source and matched the completed run without another send. This exercise requires a simulated inbox with history and run status, beyond the minimal fixture in `tests/fixture.py`. The production T3 OAuth path and physical Mac voice still need verification. Neither exercise requires sending a message to a real T3 thread.

### Windows voice check with generated audio

Use the separate `voice-companion-project-voice-windows-x86_64` check
artifact from the same successful native build. The ordinary app ZIP stays
separate. Extract the check into a new folder. Sign in to the native Codex
CLI and make sure a Windows US English speech synthesis voice is installed.
From that folder, run the script in Windows PowerShell 5.1.

```powershell
powershell.exe -NoProfile -File .\project-voice.ps1
```

This starts a signed-in Live call and sends three generated phrases to OpenAI.
It uses an in-memory audio source and a decoded audio sink, with the microphone
and speakers unused. Synthetic project records and a simulated inbox keep T3
and GitHub out of the test. A test-only approval queues one request in memory.
The runner checks the corrected source URL without launching a browser.
It reports counts and discards the child output. Returned signal measures
audio energy. Check intelligibility, physical audio, source opening, native
approval and the real T3 connection separately.

An isolated integration harness can add `-FixtureReceipt` to obtain the
random identifier of the in-memory test request and the index of its exact
wording. The optional receipt is `ferry-v1-<index>-<UUID>`. It is available
only for “Check the radio.” (0), “Check the radio” (1), “check the radio.”
(2) or “check the radio” (3), with the exact Blue Ferry revision and mission
marker. Any other wording reports `unavailable`. The receipt contains no
transcript. It grants no T3 access. Never replay it against a real inbox.

For a separate offline reader exercise, create an empty directory and run
`python3 tests/seed-ferries.py <empty-directory>` from this checkout. It
creates two fictional Git repositories and checks that both heads match
the voice fixture. In the Blue Ferry repository, the result is line 21
of `.atelier/missions/blue-ab12/mission.md`. No real server is configured by
this command.

## Download or publish a build

See [Install a native build](#install-a-native-build) for downloads and
platform checks. The artifacts are development builds with the names and
layouts listed there; the workflow keeps the Mac ZIP and Linux tarball
intact and wraps the Windows executable in a ZIP.

Maintainers can build a reviewed commit by pushing its version tag. Commit the unused version in `Cargo.toml` and `Cargo.lock` and increment `CFBundleVersion` in `scripts/bundle-mac` first. Then run these commands in Bash.

```sh
package=$(cargo pkgid --locked)
version=${package##*[@#]}
git tag -a "v$version" -m "Voice Companion $version" &&
  git push origin "refs/tags/v$version"
```

Only pushes of tags matching `v*` trigger the workflow. It uploads run artifacts and never creates a tag or a GitHub Release.
