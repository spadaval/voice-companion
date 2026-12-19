# Voice Companion

Start a voice conversation from a floating GPUI pill. The microphone stays off until you start a call. The app uses the Codex CLI on the same computer and sends speech to OpenAI. It has no browser, file, or T3 Code tools.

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

Install stable Rust and the Apple Command Line Tools. Run `./scripts/bundle-mac` on Apple silicon. It builds the native executable, adds the microphone usage description, signs the local development bundle and verifies its signature. The app and `voice-companion-macos-arm64.zip` are in `target/` unless you set `CARGO_TARGET_DIR`. GPUI compiles Metal shaders at runtime. No CLI or account credentials are included in the archive. Windows and Intel Mac builds are untested.

## Live regression test

`./tests/live-linux /absolute/path/to/voice-companion` uses the signed-in account for two short calls. It needs Xvfb, xauth, xdotool, Python 3, espeak-ng, PulseAudio and its utilities. It creates a private display and a private audio server with synthetic input and a separate output monitor. It checks idle, actual capture and playback stream changes, incoming audio energy, speaker suppression during Interrupt, audible follow-up with the same microphone stream, replacement of both streams on Reset, hangup and exit. It does not evaluate speech accuracy or physical devices.

## Download or publish a build

Sign in to GitHub, open **Actions → Native builds**, choose a tag run, then download the artifact for your platform. The Mac ZIP is ad hoc signed. Linux and experimental Windows builds are unsigned. These are development builds. Windows requires a native Codex executable on PATH or in `COMPANION_CODEX`.

Maintainers can build a reviewed commit by choosing an unused version and pushing that tag explicitly. For example, for version 0.1.0 run

```sh
git tag -a v0.1.0 -m 'Voice Companion 0.1.0'
git push origin refs/tags/v0.1.0
```

Only pushes of tags matching `v*` trigger the workflow. It uploads run artifacts and never creates a tag or a GitHub Release.
