# LoRA voice client

LoRA is the Life on Rails Assistant. Start a voice conversation from the
floating pill and ask about your notes, your day, your tasks, your projects
or your T3 Code threads. LoRA can also use a browser you open for it.
Anything it sends or changes waits for your click.

Your microphone stays off until you start a call. During a call OpenAI
processes your speech, and also whatever LoRA looks up to answer you. That
includes the notes it reads. See [Privacy](#privacy).

**Upgrading from 0.3?** The `COMPANION_*` environment variables no longer
do anything. Use the settings page instead. See
[Upgrade and roll back](#upgrade-and-roll-back).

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
on the same computer, signed in with ChatGPT. API-key accounts are
rejected. LoRA finds the CLI by itself, and its settings page can sign you
in. The CLI interfaces LoRA uses are experimental, so a new CLI version can
break it. Linux was tested with version 0.178.0.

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

Install Codex with [Homebrew](https://formulae.brew.sh/cask/codex) if you
need it: `brew install --cask codex`.

### Windows x64

Windows builds are unsigned and experimental. Extract the ZIP to a stable
folder before running it. Windows may warn about an unknown publisher;
only allow the copy if you trust its source. No administrator install is
needed.

Install the Codex CLI for Windows. A copy inside WSL is not enough, and
neither is the Codex desktop app. LoRA finds `codex.exe` on `PATH`, in
OpenAI's own install folder and inside an npm install.

### Linux x64

The unsigned Linux build is made on Ubuntu 24.04; other distributions are
unverified. Use an X11 desktop with PulseAudio or PipeWire's PulseAudio
service and a working Vulkan driver. From the download directory:

```sh
tar xzf voice-companion-linux-x86_64.tar.gz
cd voice-companion-linux-x86_64
./voice-companion
```

The tar archive preserves the executable permission. If startup reports a
missing shared library, `ldd ./voice-companion` identifies missing runtime
libraries. `scripts/linux-deps` is for build hosts, not a client installer.

### Set up and check a call

1. Open LoRA and choose the settings button. If **ChatGPT** says "Signed
   out", choose **Sign in** and finish in your browser.
2. Choose **Start voice** and grant microphone access if asked. If you
   missed the question, on a Mac check [Privacy & Security → Microphone](https://support.apple.com/guide/mac-help/control-access-to-the-microphone-on-mac-mchla1b1e1fe/mac)
   for **Voice Companion**. On Windows, turn on microphone access for
   desktop apps in [Settings → Privacy & security → Microphone](https://support.microsoft.com/en-us/windows/privacy/turn-on-app-permissions-for-your-microphone-in-windows).
3. Wait for **Listening** and ask it to count to twenty. Check that it
   hears you and that you hear it. Try both mute buttons and **Interrupt**.
4. Choose **End call**, then **×** to quit.

### Upgrade and roll back

1. End the call, quit the old app with **×** and keep a copy of it: the
   whole **Voice Companion.app** on a Mac, the whole folder elsewhere.
2. Put the new version in its place. Your ChatGPT sign-in, `companion_t3`
   registration and browser profile carry over.
3. Open the settings page and set again what you had in `COMPANION_*`
   variables: microphone, speaker and browser. Your project list and inbox
   ID are no longer needed. LoRA gets them from T3 Code and LoR.
4. Repeat the check above.

To roll back, quit and put the old copy back, with its variables. A Mac may ask for microphone
permission again.

## Using LoRA

Drag the left side to move the pill where the window manager supports it. Hover over each circular control to see its action.

- **Microphone** toggles capture. **Speaker** toggles playback. Both settings carry over until you quit.
- **Interrupt** (pause bars) silences playback locally and asks Live to abandon the reply. You can speak again in the same conversation. Playback follows your speaker setting when Live transcribes speech that starts after it acknowledges the stop. If muted, unmute the mic first.
- A stop request is best effort. **Local stop only** means the request failed or the acknowledgment lacked timing data. Press **Resume audio** (play triangle) to restore your speaker setting in that call. Live may still generate audio while the speaker is silent.
- **Reset · new chat** (circular arrow) drops the connection and starts a fresh conversation. Wait for Listening before speaking.
- **End call** releases both devices. **×** cancels setup while connecting and quits while idle.
- Muting either device keeps the session open. End the call to stop using it. Custom-client billing and the resolved model are unverified.

The colored bars reflect activity inferred from transcript events. They are
not a volume meter. When LoRA reads something to answer you, the pill lists
it. Choose an entry to open it.

## Settings

Choose the settings button while no call is running. Changes apply to the
next call.

| Setting | What it does |
| --- | --- |
| **Microphone**, **Speaker** | Use the system default, or pick one device. If a picked device is missing, the call fails instead of using another one. |
| **Browser** | Lets LoRA use the [Chrome you open for it](#browser). |
| **ChatGPT** | Whether the Codex CLI is signed in. |
| **Home server** | The computer that runs T3 Code and LoR. Copy the address you open T3 Code at, then choose **Paste**. |
| **T3 Code** | Whether LoRA can use T3 Code. **Connect** registers T3 with the Codex CLI and opens its sign-in page. |
| **Life on Rails** | Whether LoR answers. |

**Open file** opens the settings file, which holds three more settings:
`codex` (the full path of the CLI, if LoRA can't find it), `browser_port`
(9222) and `lor` (LoR's address, if it isn't port 3847 on the home server).

### Notes, tasks and your day

LoRA reads these from [Life on Rails](https://github.com/spadaval/life-on-rails)
on your home server. LoR must be reachable from this computer, for example
over Tailscale. LoRA can search and read every note in the vault LoR uses,
and see your day, tasks, goals and people. It cannot change them.

Try "What did I decide about the heating?" or "What's left today?"

### T3 Code and projects

LoRA can search and read your threads, check on their work, start a thread,
send a message to one, and leave a message for your LoR assistant. Each
send shows its destination and exact text first. **Allow once** sends it.
**Deny** drops it. Saying yes aloud does nothing.

LoRA can also say where a project stands. It covers the projects in T3 Code
that are public on GitHub and use [Atelier](https://github.com/spadaval/atelier),
and it reads what is pushed there, not uncommitted work.

**Connect** adds a server named `companion_t3` to your Codex configuration,
so other Codex sessions on this computer can use it too. Remove it with
`codex mcp remove companion_t3`.

If a send is unconfirmed, check T3 Code before you ask again. LoRA never
resends by itself.

### Browser

Turn on **Browser** and start Chrome with its own profile. On Linux:

```sh
google-chrome --user-data-dir="$HOME/.voice-browser" --remote-debugging-address=127.0.0.1 --remote-debugging-port=9222
```

On a Mac:

```sh
open -na "Google Chrome" --args --user-data-dir="$HOME/.voice-browser" --remote-debugging-address=127.0.0.1 --remote-debugging-port=9222
```

Open only tabs you want to share. The port lets any program on this
computer control that browser, so never forward it. Quit that Chrome to
disconnect.

LoRA can list tabs, focus one and read its text and controls. Each
screenshot, navigation, click and text entry needs **Allow once**. Frames
from other sites, custom widgets and passwords aren't supported.

## Privacy

- LoRA stores no audio and no transcripts. Each call starts fresh.
- Everything LoRA reads during a call may go to OpenAI under your ChatGPT
  login: parts of notes, tasks, thread messages, page text and approved
  screenshots. It reads without asking. It hides common key and token
  formats, but it can't recognize every secret.
- Text in a page, note or thread can try to steer LoRA. Read each approval
  before you allow it.
- **Interrupt** stops speech only. A new request replaces the one before
  it. Work already sent to T3 Code carries on after the call.

A call uses GPT-Live 1.2 through the Codex CLI's experimental interface,
and a separate `gpt-6.1-terra` worker does the reading.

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

The real T3 sign-in and physical Mac and Windows voice still need checking by hand.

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
