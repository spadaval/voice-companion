# LoRA voice client

LoRA is the Life on Rails Assistant. Start a voice conversation from the
floating pill. Your microphone stays off until you start a call. During a
call OpenAI processes your speech and responses through the Codex CLI on
this computer. A new call starts with no transcript, previous selection
or personal notes. Optional connections let you inspect Chromium tabs,
send approved work to T3 Code and leave a follow-up in the same assistant
inbox you use elsewhere.

**Upgrading Voice Companion.** Keep your existing executable location,
`COMPANION_*` settings, Codex login and `companion_t3` registration.
The pill now says LoRA. The executable name, application ID, macOS bundle
name and signing process are unchanged. There is no profile migration.
After replacing a development build, check the microphone permission again
before relying on it. If the microphone, speaker or sign-in is unavailable
the app reports the problem. Close the new build and reopen the old one
to roll back.

## Try the Apple silicon prototype

This build targets macOS 14 or newer. I tested startup on an M2 Air running macOS 26.5.2. Microphone capture and voice playback on macOS are unverified.

Unzip the Mac build and open **Voice Companion.app**. Look for the floating pill at the top of the screen. The app has no Dock icon. Choose **Start voice** to make a call and grant microphone access when prompted. Use **End call** and then **×** to quit.

Calls need the Codex CLI on the same Mac signed in with ChatGPT. If needed, install it with [Homebrew](https://formulae.brew.sh/cask/codex) using `brew install --cask codex`. Run `codex login status` in Terminal to check, or `codex login` to sign in. Finder launches also search `/opt/homebrew/bin` and `/usr/local/bin`. For a custom CLI location, quit the app and launch it from its directory with the following command.

```sh
command -v codex && open --env "PATH=$PATH" --env "COMPANION_CODEX=$(command -v codex)" "Voice Companion.app"
```

This is an ad hoc signed development build. macOS may block downloaded copies or ask for microphone permission again after an update. You can build locally with the instructions below.

## Try the Linux prototype

Use an X11 desktop with PulseAudio or PipeWire's PulseAudio service and a working Vulkan driver. Sign in to the Codex CLI with ChatGPT. The tested version was 0.178.0. The companion rejects API-key accounts. Open a terminal in the directory containing the executable and run it.

```sh
codex login status
./voice-companion
```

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

Tool access is optional. Start the app from a terminal after choosing the services to connect. Quit any running copy first. On Linux run `./voice-companion` from that terminal. On macOS use `open --env COMPANION_CDP_PORT=9222 --env COMPANION_T3=1 "Voice Companion.app"` with just the options you want.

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
export COMPANION_T3=1
```

Choose read-only access to search and check status. Sending work also requires permission to start or steer threads. Registration is part of your Codex configuration and may make this server available to other Codex sessions. Remove it with `codex mcp remove companion_t3` when no longer needed.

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
   runs with multiple inputs. A reference can identify a recent matching
   prompt. It cannot prove who wrote it. Check the original inbox in T3.
   A completed run alone cannot establish that an external action succeeded.

The voice client never resends an uncertain handoff. Asking again and
approving again creates another request. The client keeps no local
outbox, reminder database or call history. The source reference is plain
text and cannot grant access or authorize another action.

### Privacy and call lifetime

A call opens a separate, ephemeral Codex worker requesting `gpt-6.1-terra` with low reasoning. It uses your ChatGPT login and no direct Responses API client. A separate Codex connection handles MCP authentication and calls without starting a model turn. The native app owns the current tab, thread, pending action and monitored run. It only accepts one browser or T3 write per delegation.

Enabling a connection allows reads during a call without further prompts. Tab titles and origins, visible text, control labels, approved screenshots, project and thread names, recent messages and tool results may go to OpenAI. The app masks some common credential patterns in text, but it cannot reliably identify private data. Review what is open before you connect. Keep sensitive accounts, secrets and private conversations out of the connected profile and workspace. Content on a page or in a thread can try to influence the assistant. Review each action carefully, including any text it would send.

**Interrupt** affects speech. It leaves approvals and work alone. Ask for the result if you stopped its announcement. Drag the pill up by its left edge if a prompt extends below the screen. A newer delegation supersedes the previous local turn or status watch and dismisses any unanswered prompt. Already dispatched work may continue. Reset, hangup and lost calls discard local context. Retry starts a fresh call. The app never automatically repeats an uncertain write. Ask for status before resending.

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

## Download or publish a build

Sign in to GitHub, open **Actions → Native builds**, choose a tag run, then download the artifact for your platform. The Mac ZIP is ad hoc signed. Linux and experimental Windows builds are unsigned. These are development builds. Windows requires a native Codex executable on PATH or in `COMPANION_CODEX`.

Maintainers can build a reviewed commit by pushing its version tag. Commit the unused version in `Cargo.toml` and `Cargo.lock` first. Then run these commands in Bash.

```sh
package=$(cargo pkgid --locked)
version=${package##*[@#]}
git tag -a "v$version" -m "Voice Companion $version" &&
  git push origin "refs/tags/v$version"
```

Only pushes of tags matching `v*` trigger the workflow. It uploads run artifacts and never creates a tag or a GitHub Release.
