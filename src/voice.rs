use crate::{
    codex::Server,
    jobs::{self, Approval, Link},
    settings::Settings,
};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use libwebrtc::{
    audio_track::RtcAudioTrack,
    data_channel::{DataChannel, DataChannelState},
    peer_connection::{OfferOptions, PeerConnection, PeerConnectionState},
    peer_connection_factory::{PeerConnectionFactory, native::PeerConnectionFactoryExt},
    session_description::{SdpType, SessionDescription},
};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::time::{self, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Connecting,
    Listening,
    Hearing,
    Speaking,
    Interrupted,
    LocalStopOnly,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controls {
    pub mic: bool,
    pub speaker: bool,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            mic: true,
            speaker: true,
        }
    }
}
#[derive(Clone, Copy)]
pub enum Action {
    Start,
    End,
    Interrupt,
    Resume,
    Reset,
    Mic,
    Speaker,
    /// List the sound devices for the settings page. Ignored during a call.
    Devices,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    pub controls: Controls,
    pub error: Option<&'static str>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            phase: Phase::Ready,
            controls: Controls::default(),
            error: None,
        }
    }
}
impl State {
    pub fn connected(&self) -> bool {
        matches!(
            self.phase,
            Phase::Listening
                | Phase::Hearing
                | Phase::Speaking
                | Phase::Interrupted
                | Phase::LocalStopOnly
        )
    }
    pub fn active(&self) -> bool {
        self.connected() || self.phase == Phase::Connecting
    }
    fn interrupted(&self) -> bool {
        matches!(self.phase, Phase::Interrupted | Phase::LocalStopOnly)
    }
    // Suppression is transient. Never overwrite a user's speaker preference.
    fn effective_controls(&self) -> Controls {
        Controls {
            speaker: self.controls.speaker && !self.interrupted(),
            ..self.controls
        }
    }
    fn apply(&mut self, action: Action) {
        match action {
            Action::Start | Action::Reset => {
                self.phase = Phase::Connecting;
                self.error = None;
            }
            Action::Interrupt => {
                if self.connected() {
                    self.phase = Phase::Interrupted;
                }
            }
            Action::Resume => {
                if self.phase == Phase::LocalStopOnly {
                    self.phase = Phase::Listening;
                }
            }
            Action::End => {
                self.phase = Phase::Ready;
                self.error = None;
            }
            Action::Mic => self.controls.mic = !self.controls.mic,
            Action::Speaker => self.controls.speaker = !self.controls.speaker,
            Action::Devices => (),
        }
    }
}

// There is only one media owner. A reset drops the old connection (and all
// of its event receivers) before setting up a new one.
pub async fn run(
    actions: Receiver<Action>,
    states: Sender<State>,
    ui: Sender<Approval>,
    links: Sender<Vec<Link>>,
    found: Sender<Devices>,
) {
    let mut state = State::default();
    loop {
        if !state.active() {
            let Ok(action) = actions.recv().await else {
                return;
            };
            if matches!(action, Action::Devices) {
                if let Ok(devices) = devices() {
                    let _ = found.try_send(devices);
                }
                continue;
            }
            state.apply(action);
            if states.send(state).await.is_err() {
                return;
            }
            continue;
        }
        let result = call(&actions, &states, &mut state, ui.clone(), links.clone()).await;
        match result {
            Ok(Some(action)) => state.apply(action),
            Ok(None) => return,
            Err(_) if states.is_closed() => return,
            Err(e) => {
                state.phase = Phase::Failed;
                state.error = Some(reason(&e));
                eprintln!("Voice call failed: {}", state.error.unwrap());
            }
        }
        if states.send(state).await.is_err() {
            return;
        }
    }
}
fn reason(error: &anyhow::Error) -> &'static str {
    // Only show known, locally generated diagnostics.
    let message = error.to_string();
    for label in [
        "Codex CLI unavailable",
        "Invalid MCP configuration",
        "Run codex login first",
        "Codex rejected voice setup",
        "Codex did not detach",
        "Codex failed to detach",
        "No microphone",
        "No speaker",
        "Audio unavailable",
        "Setup mute failed",
        "Invalid audio device",
        "Setup timed out",
        "Voice disconnected",
        "Check settings file",
        "Live session closed",
        "Track control failed",
        "Mic stop failed",
        "Audio control failed",
        "Codex exited",
        "Live error",
        "Voice not negotiated",
    ] {
        if message == label {
            return label;
        }
    }
    "Voice setup failed"
}

enum Event {
    Open,
    Closed,
    Live(Value),
}

// Index zero is the default on PulseAudio. An explicit device name must
// match exactly and uniquely. Never silently substitute another microphone.
fn device(wanted: Option<&str>, count: i16, name: impl Fn(u16) -> String) -> Result<u16> {
    let Some(wanted) = wanted else {
        return Ok(0);
    };
    let mut matches = (0..count.max(0) as u16).filter(|&i| name(i) == wanted);
    let index = matches.next().context("Invalid audio device")?;
    ensure!(matches.next().is_none(), "Invalid audio device");
    Ok(index)
}

struct Audio(PeerConnectionFactory);
impl Drop for Audio {
    fn drop(&mut self) {
        self.0.set_adm_recording_enabled(false);
        self.0.set_adm_playout_enabled(false);
        self.0.release_platform_adm();
    }
}
impl Audio {
    /// Holds the sound system with the microphone and speaker both off.
    fn open() -> Result<Self> {
        let f = PeerConnectionFactory::default();
        ensure!(f.acquire_platform_adm(), "Audio unavailable");
        let audio = Self(f);
        audio.0.set_adm_recording_enabled(false);
        audio.0.set_adm_playout_enabled(false);
        Ok(audio)
    }
}

/// The names of the sound devices the settings page can offer.
#[derive(Clone, Debug, Default)]
pub struct Devices {
    pub microphones: Vec<String>,
    pub speakers: Vec<String>,
}

/// A name that two devices share cannot be told apart, so it is left out.
fn devices() -> Result<Devices> {
    let audio = Audio::open()?;
    let f = &audio.0;
    let unique = |count: i16, name: &dyn Fn(u16) -> String| {
        let names: Vec<String> = (0..count.max(0) as u16).map(name).collect();
        let once = |n: &&String| !n.is_empty() && names.iter().filter(|o| o == n).count() == 1;
        names.iter().filter(once).cloned().collect()
    };
    Ok(Devices {
        microphones: unique(f.recording_devices(), &|i| f.recording_device_name(i)),
        speakers: unique(f.playout_devices(), &|i| f.playout_device_name(i)),
    })
}

struct Call {
    pc: PeerConnection,
    channel: DataChannel,
    track: RtcAudioTrack,
    audio: Audio,
    events: Receiver<Event>,
}

impl Drop for Call {
    fn drop(&mut self) {
        self.track.set_enabled(false);
        self.audio.0.set_adm_recording_enabled(false);
        self.audio.0.set_adm_playout_enabled(false);
        self.channel.close();
        self.pc.close();
    }
}

fn peer(
    f: &PeerConnectionFactory,
    track: &RtcAudioTrack,
) -> Result<(PeerConnection, DataChannel, Receiver<Event>)> {
    let pc = f.create_peer_connection(Default::default())?;
    pc.add_track(track.clone().into(), &["companion"])?;
    let channel = pc.create_data_channel("oai-events", Default::default())?;
    let (tx, events) = async_channel::unbounded();
    let data = tx.clone();
    channel.on_message(Some(Box::new(move |msg| {
        if let Ok(v) = serde_json::from_slice(msg.data) {
            let _ = data.try_send(Event::Live(v));
        }
    })));
    let status = tx.clone();
    channel.on_state_change(Some(Box::new(move |s| {
        let event = match s {
            DataChannelState::Open => Event::Open,
            DataChannelState::Closed => Event::Closed,
            _ => return,
        };
        let _ = status.try_send(event);
    })));
    pc.on_connection_state_change(Some(Box::new(move |s| {
        if matches!(
            s,
            PeerConnectionState::Failed
                | PeerConnectionState::Closed
                | PeerConnectionState::Disconnected
        ) {
            let _ = tx.try_send(Event::Closed);
        }
    })));

    Ok((pc, channel, events))
}
async fn negotiate(
    pc: &PeerConnection,
    rpc: Server,
    verify_silent: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let offer = pc
        .create_offer(OfferOptions {
            offer_to_receive_audio: Some(true),
            ..Default::default()
        })
        .await?;
    let sdp = offer.to_string();
    ensure!(
        sdp.contains("a=sendrecv") && sdp.contains("opus/48000"),
        "Voice not negotiated"
    );
    pc.set_local_description(offer).await?;
    let answer = rpc.answer(sdp).await?;
    ensure!(
        answer.contains("a=sendrecv") && answer.contains("opus/48000"),
        "Voice not negotiated"
    );
    verify_silent()?;
    pc.set_remote_description(SessionDescription::parse(&answer, SdpType::Answer)?)
        .await?;

    Ok(())
}

impl Call {
    fn controls(&self, c: Controls) -> Result<()> {
        self.track.set_enabled(c.mic);
        ensure!(self.track.enabled() == c.mic, "Track control failed");
        let f = &self.audio.0;
        // The ADM proxy forgets that recording was running when disabled.
        // Re-enabling its flag alone leaves an apparently live but silent call.
        if c.mic && !f.adm_recording_enabled() {
            f.set_adm_recording_enabled(true);
            ensure!(
                f.init_recording() && f.start_recording() && f.recording_is_initialized(),
                "No microphone"
            );
        } else if !c.mic && f.adm_recording_enabled() {
            ensure!(f.stop_recording(), "Mic stop failed");
            f.set_adm_recording_enabled(false);
        }
        f.set_adm_playout_enabled(c.speaker);
        ensure!(
            f.adm_recording_enabled() == c.mic && f.adm_playout_enabled() == c.speaker,
            "Audio control failed"
        );
        Ok(())
    }
    fn verify_silent(&self) -> Result<()> {
        ensure!(
            !self.track.enabled()
                && !self.audio.0.adm_recording_enabled()
                && !self.audio.0.adm_playout_enabled(),
            "Setup mute failed"
        );
        Ok(())
    }

    async fn open(settings: &Settings) -> Result<Self> {
        let audio = Audio::open()?;
        let f = &audio.0;
        ensure!(
            f.recording_devices() > 0
                && f.set_recording_device(device(
                    settings.microphone.as_deref(),
                    f.recording_devices(),
                    |i| f.recording_device_name(i)
                )?),
            "No microphone"
        );
        ensure!(
            f.playout_devices() > 0
                && f.set_playout_device(device(
                    settings.speaker.as_deref(),
                    f.playout_devices(),
                    |i| f.playout_device_name(i)
                )?),
            "No speaker"
        );
        let rpc = Server::open().await?;
        let track = f.create_device_audio_track("microphone");
        track.set_enabled(false);
        let (pc, channel, events) = peer(f, &track)?;
        let call = Self {
            pc,
            channel,
            track,
            audio,
            events,
        };
        call.verify_silent()?;
        negotiate(&call.pc, rpc, || call.verify_silent()).await?;
        loop {
            match call.events.recv().await? {
                Event::Open => break,
                Event::Closed => bail!("Voice disconnected"),
                Event::Live(v) if v["type"] == "error" || v["type"] == "session.closed" => {
                    bail!("Live error")
                }
                _ => (),
            }
        }
        call.verify_silent()?;
        Ok(call)
    }
}

// Codex v3 accepts a speakable context item, not Realtime's response.cancel.
// This steers the model. Only the local playout gate guarantees silence.
#[derive(Default)]
struct Interrupt {
    sequence: u64,
    end_ms: Option<u64>,
}

impl Interrupt {
    fn request(&mut self) -> Value {
        self.sequence += 1;
        self.end_ms = None;
        json!({
            "type": "session.context.append",
            "event_id": format!("interrupt-{}",self.sequence),
            "channel": "speakable",
            "content": [{
                "type": "input_text",
                "text": "Stop speaking immediately. Abandon the current response and do not resume it. Say nothing at all, not even an acknowledgment. Wait silently for the next user request. Then answer that request normally."
            }]
        })
    }

    fn handle_error(&self, state: &mut State, event: &Value) -> bool {
        let Some(id) = event["error"]["event_id"].as_str() else {
            return false;
        };
        let Some(number) = id
            .strip_prefix("interrupt-")
            .and_then(|s| s.parse::<u64>().ok())
        else {
            return false;
        };
        if number == 0 || number > self.sequence {
            return false;
        }
        if number == self.sequence && state.interrupted() {
            state.phase = Phase::LocalStopOnly;
        }
        true
    }

    // The ordered channel gives us an untagged acknowledgment. Only one
    // session.context.append can be outstanding. Receipt does not mean the
    // old audio has drained, so keep playout off until new speech.
    fn acknowledged(&mut self, state: &mut State, event: &Value) {
        if state.phase == Phase::Interrupted && self.end_ms.is_none() {
            self.end_ms = event["end_ms"].as_u64();
            if self.end_ms.is_none() {
                state.phase = Phase::LocalStopOnly;
            }
        }
    }

    fn transcript(&self, state: &mut State, event: &Value) {
        if event["type"] == "input_transcript.added" {
            if state.interrupted() {
                // Compare server audio times. A pre-click transcript may be
                // delivered late, and punctuation can arrive by itself.
                let Some((cutoff, start)) = self.end_ms.zip(event["start_ms"].as_u64()) else {
                    return;
                };
                if state.phase == Phase::LocalStopOnly || start < cutoff || !has_word(event) {
                    return;
                }
            }
            if state.controls.mic {
                state.phase = Phase::Hearing;
            }
        } else if !state.interrupted() {
            state.phase = Phase::Speaking;
        }
    }
}

// Live can ask again under a new ID after receiving a result. It has no
// turn key linking a delegation to input audio. Never run an unpaired
// delegation later on the strength of unrelated speech.
struct Speech {
    latest_ms: Option<u64>,
    fresh: bool,
    answered: bool,
}

impl Default for Speech {
    fn default() -> Self {
        Self {
            latest_ms: None,
            // The first request cannot repeat an earlier one, even if it
            // overtakes the words it came from.
            fresh: true,
            answered: false,
        }
    }
}

impl Speech {
    fn observe(&mut self, event: &Value, listening: bool) {
        let Some(start) = event["start_ms"].as_u64() else {
            return;
        };
        if event["type"] != "input_transcript.added"
            || !has_word(event)
            || self.latest_ms.is_some_and(|latest| start <= latest)
        {
            return;
        }
        self.latest_ms = Some(start);
        self.fresh = listening;
        self.answered = !listening;
    }
}

fn has_word(event: &Value) -> bool {
    event["item"]["text"]
        .as_str()
        .is_some_and(|s| s.chars().any(char::is_alphanumeric))
}

#[derive(Default)]
struct Delegations {
    seen: HashSet<String>,
    speech: Speech,
}

enum Handoff {
    Dispatch(jobs::Request),
    Acknowledge(Value),
    Ignore,
}

const REPEATED: &str =
    "No new request was started. If you meant to change something, please say it again.";

impl Delegations {
    fn transcript(&mut self, event: &Value, listening: bool) {
        self.speech.observe(event, listening);
    }

    fn pause(&mut self) {
        self.speech.fresh = false;
        self.speech.answered = true;
    }

    fn replied(&mut self, reply: &jobs::Reply) {
        if !reply.answer {
            // The user may be speaking over a progress note or news of
            // earlier work. What they say is still a new request.
            return;
        }
        // A trailing fragment or approval discussion during this job
        // cannot authorize a new handoff after the result. Already
        // delivered corrections supersede the job before this point.
        self.speech.fresh = false;
        self.speech.answered = false;
    }

    fn route(&mut self, event: &Value) -> Handoff {
        let Some(job) = jobs::Request::parse(event, &mut self.seen) else {
            return Handoff::Ignore;
        };
        if std::mem::take(&mut self.speech.fresh) {
            return Handoff::Dispatch(job);
        }
        // A silent drop can leave Live waiting for this ID. Acknowledge
        // at most once between inputs/results to avoid a feedback loop.
        // Do not replace the current worker, selection or approval.
        if std::mem::replace(&mut self.speech.answered, true) {
            return Handoff::Ignore;
        }
        Handoff::Acknowledge(jobs::append(&job.id, REPEATED))
    }
}

async fn call(
    actions: &Receiver<Action>,
    states: &Sender<State>,
    state: &mut State,
    ui: Sender<Approval>,
    links: Sender<Vec<Link>>,
) -> Result<Option<Action>> {
    let settings = Settings::load()?;
    let connecting = time::timeout(Duration::from_secs(25), Call::open(&settings));
    tokio::pin!(connecting);
    let call = loop {
        tokio::select! {
            biased;
            a = actions.recv() => match a.ok() {
                None => return Ok(None),
                Some(Action::End) => return Ok(Some(Action::End)),
                Some(a @ (Action::Mic | Action::Speaker)) => {
                    state.apply(a);
                    states.send(*state).await?;
                }
                Some(_) => continue,
            },
            result = &mut connecting => break result.context("Setup timed out")??,
        }
    };
    call.controls(state.controls)?;
    state.phase = Phase::Listening;
    states.send(*state).await?;
    let mut delegations = Delegations::default();
    let (submit, inbox) = async_channel::unbounded();
    let (replies, results) = async_channel::unbounded();
    let worker = jobs::run(settings.clone(), inbox, replies, ui, links);
    tokio::pin!(worker);
    let mut current = None;
    let mut quiet = Instant::now();
    let mut interrupt = Interrupt::default();
    loop {
        let previous = *state;
        tokio::select! {
            biased;
            action = actions.recv() => match action.ok() {
                Some(a @ (Action::Mic | Action::Speaker | Action::Resume)) => {
                    state.apply(a);
                    if !state.controls.mic { delegations.pause(); }
                },
                Some(Action::Interrupt) if state.interrupted() => continue,
                Some(Action::Interrupt) => {
                    delegations.pause();
                    state.apply(Action::Interrupt);
                    // Stop the speaker before queuing anything for the server.
                    call.controls(state.effective_controls())?;
                    let request = interrupt.request();
                    if call.channel.send(&serde_json::to_vec(&request)?, false).is_err() {
                        state.phase = Phase::LocalStopOnly;
                    }
                    states.send(*state).await?;
                    continue;
                }
                Some(Action::Start | Action::Devices) => continue,
                other => return Ok(other),
            },
            event = call.events.recv() => match event? {
                Event::Closed => bail!("Voice disconnected"),
                Event::Open => (),
                Event::Live(v) => match v["type"].as_str().unwrap_or_default() {
                    "error" if interrupt.handle_error(state, &v) => (),
                    "error" => bail!("Live error"),
                    "session.context.appended" => interrupt.acknowledged(state, &v),
                    "session.closed" => bail!("Live session closed"),
                    "delegation.created" => {
                        match delegations.route(&v) {
                            Handoff::Dispatch(request) => {
                                current = Some(request.id.clone());
                                submit.try_send(request).map_err(|_|anyhow::anyhow!("Worker closed"))?;
                            }
                            Handoff::Acknowledge(answer) if !state.interrupted() => {
                                call.channel.send(&serde_json::to_vec(&answer)?, false)
                                    .context("Voice disconnected")?;
                            }
                            _ => (),
                        }
                    }
                    "input_transcript.added" | "output_transcript.added" => {
                        interrupt.transcript(state, &v);
                        delegations.transcript(&v, state.controls.mic && state.phase == Phase::Hearing);
                        quiet = Instant::now() + Duration::from_millis(1100);
                    }
                    _ => (),
                }
            },
            reply = results.recv() => {
                let reply = reply?;
                if current.as_ref()==Some(&reply.id) && !state.interrupted() {
                    call.channel.send(&serde_json::to_vec(&jobs::append(&reply.id,&reply.text))?,false)
                        .context("Voice disconnected")?;
                    delegations.replied(&reply);
                }
            }
            () = &mut worker => bail!("Worker closed"),
            _ = time::sleep_until(quiet), if matches!(state.phase, Phase::Speaking | Phase::Hearing) => {
                state.phase = Phase::Listening;
            }
        }
        if previous.effective_controls() != state.effective_controls() {
            call.controls(state.effective_controls())?;
        }
        if previous != *state {
            states.send(*state).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queued_actions_cannot_start_a_second_call() {
        let (tx, rx) = async_channel::unbounded();
        let (states, updates) = async_channel::unbounded();
        for action in [
            Action::Start,
            Action::Reset,
            Action::Interrupt,
            Action::Mic,
            Action::End,
        ] {
            tx.try_send(action).unwrap();
        }
        let mut state = State {
            phase: Phase::Connecting,
            ..State::default()
        };
        assert!(matches!(
            call(
                &rx,
                &states,
                &mut state,
                async_channel::unbounded().0,
                async_channel::unbounded().0
            )
            .await
            .unwrap(),
            Some(Action::End)
        ));
        assert!(!updates.try_recv().unwrap().controls.mic);
        assert!(updates.is_empty());
    }
    fn reply(answer: bool) -> jobs::Reply {
        jobs::Reply {
            id: "first".into(),
            text: "Done.".into(),
            answer,
        }
    }

    #[test]
    fn a_correction_spoken_over_a_progress_note_is_a_new_request() {
        let mut jobs = Delegations::default();
        dispatch(&mut jobs, "first");
        jobs.transcript(&speech(10, "No, Blue Ferry"), true);
        jobs.replied(&reply(false));
        dispatch(&mut jobs, "correction");
        jobs.replied(&reply(true));
        // News of work that was sent earlier arrives as the user speaks again.
        jobs.transcript(&speech(20, "And the radio?"), true);
        jobs.replied(&reply(false));
        dispatch(&mut jobs, "next");
    }

    fn speech(start_ms: u64, text: &str) -> Value {
        json!({"type":"input_transcript.added","start_ms":start_ms, "item":{"text":text}})
    }

    fn delegation(id: &str) -> Value {
        json!({"type":"delegation.created","item":{"id":id,"content":"Check the radio."}})
    }

    fn dispatch(jobs: &mut Delegations, id: &str) {
        assert!(matches!(jobs.route(&delegation(id)), Handoff::Dispatch(job) if job.id==id));
    }

    fn acknowledgement(jobs: &mut Delegations, id: &str) -> Value {
        let Handoff::Acknowledge(reply) = jobs.route(&delegation(id)) else {
            panic!("Expected a single reply without dispatch");
        };
        assert_eq!(reply["type"], "delegation.context.append");
        assert_eq!(reply["channel"], "speakable");
        assert_eq!(reply["delegation_item_id"], id);
        assert!(!reply.to_string().contains("Check the radio"));
        reply
    }

    #[test]
    fn an_unpaired_delegation_gets_a_reply_and_cannot_take_the_next_request() {
        let mut jobs = Delegations::default();
        dispatch(&mut jobs, "opening");
        let reply = acknowledgement(&mut jobs, "early");
        assert!(
            reply["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("again")
        );
        assert!(matches!(jobs.route(&delegation("extra")), Handoff::Ignore));
        jobs.transcript(&speech(120, "Blue"), true);
        assert!(matches!(jobs.route(&delegation("early")), Handoff::Ignore));
        assert!(matches!(
            jobs.route(&json!({"item":{"id":"missing"}})),
            Handoff::Ignore
        ));
        jobs.transcript(&speech(190, "Ferry"), true);
        dispatch(&mut jobs, "first");
        acknowledgement(&mut jobs, "before-reply");
        assert!(matches!(jobs.route(&delegation("echo")), Handoff::Ignore));
        // The user's correction reached us before the reply and still
        // supersedes the worker even if it repeats the same name.
        jobs.transcript(&speech(250, "Ferry"), true);
        dispatch(&mut jobs, "corrected");
    }

    #[test]
    fn speech_while_waiting_does_not_start_another_job_after_the_reply() {
        for phrase in ["yes", "Check the radio.", "Which inbox?", "No, Blue Ferry"] {
            let mut jobs = Delegations::default();
            jobs.transcript(&speech(10, "Blue Ferry"), true);
            dispatch(&mut jobs, "first");
            jobs.transcript(&speech(20, phrase), true);
            jobs.replied(&reply(true));
            acknowledgement(&mut jobs, "after-result");
            jobs.transcript(&speech(20, phrase), true);
            assert!(matches!(jobs.route(&delegation("repeat")), Handoff::Ignore));
            jobs.transcript(&speech(30, "No, Blue Ferry"), true);
            dispatch(&mut jobs, "new-correction");
        }
    }

    #[test]
    fn returned_speech_and_late_or_muted_input_cannot_restart_a_request() {
        let mut jobs = Delegations::default();
        jobs.transcript(&speech(190, "Ferry"), true);
        dispatch(&mut jobs, "first");
        jobs.replied(&reply(true));
        jobs.transcript(
            &json!({"type":"output_transcript.added","start_ms":290,"item":{"text":"Accepted"}}),
            true,
        );
        jobs.transcript(&speech(111, "old"), true);
        jobs.transcript(&speech(190, "replayed"), true);
        jobs.transcript(&speech(322, "."), true);
        jobs.transcript(
            &json!({"type":"input_transcript.added","item":{"text":"no clock"}}),
            true,
        );
        acknowledgement(&mut jobs, "after-result");
        jobs.transcript(&speech(360, "muted"), false);
        jobs.transcript(&speech(360, "muted"), true);
        assert!(matches!(jobs.route(&delegation("third")), Handoff::Ignore));
        jobs.transcript(&speech(390, "Ferry"), true);
        jobs.pause();
        assert!(matches!(
            jobs.route(&delegation("interrupted")),
            Handoff::Ignore
        ));
        jobs.transcript(&speech(420, "確認"), true);
        dispatch(&mut jobs, "other");
    }

    #[test]
    fn only_new_speech_releases_the_gate() {
        let mut state = State {
            phase: Phase::Speaking,
            ..State::default()
        };
        let mut stop = Interrupt::default();
        state.apply(Action::Interrupt);
        let req = stop.request();
        assert_eq!(req["type"], "session.context.append");
        assert_eq!(req["channel"], "speakable");
        assert!(state.connected());
        assert!(state.effective_controls().mic);
        assert!(state.controls.speaker);
        stop.transcript(&mut state, &speech(11000, "old"));
        assert!(!state.effective_controls().speaker);
        stop.acknowledged(&mut state, &json!({"end_ms":11200}));
        stop.transcript(&mut state, &speech(11000, "delayed"));
        stop.transcript(&mut state, &speech(11200, "."));
        stop.transcript(&mut state, &json!({"type":"output_transcript.added"}));
        assert!(!state.effective_controls().speaker);
        stop.transcript(&mut state, &speech(11400, "What"));
        assert!(state.effective_controls().speaker);
        assert_eq!(state.phase, Phase::Hearing);
    }

    #[test]
    fn muted_speaker_stays_muted_and_reset_is_separate() {
        let mut state = State {
            phase: Phase::Speaking,
            ..State::default()
        };
        let mut stop = Interrupt::default();
        state.apply(Action::Speaker);
        state.apply(Action::Interrupt);
        stop.request();
        state.apply(Action::Mic);
        stop.acknowledged(&mut state, &json!({"end_ms":100}));
        stop.transcript(&mut state, &speech(200, "muted"));
        assert!(state.interrupted());
        state.apply(Action::Mic);
        stop.transcript(&mut state, &speech(400, "unmuted"));
        assert!(!state.interrupted());
        assert!(!state.effective_controls().speaker);
        state.apply(Action::Reset);
        assert_eq!(state.phase, Phase::Connecting);
    }

    #[test]
    fn rejected_stop_leaves_call_and_local_gate_intact() {
        let mut state = State {
            phase: Phase::Interrupted,
            ..State::default()
        };
        let mut stop = Interrupt::default();
        let event = |id: Value| json!({"type":"error","error":{"event_id":id}});
        let first = stop.request();
        let second = stop.request();
        assert!(stop.handle_error(&mut state, &event(first["event_id"].clone())));
        assert_eq!(state.phase, Phase::Interrupted);
        assert!(stop.handle_error(&mut state, &event(second["event_id"].clone())));
        assert_eq!(state.phase, Phase::LocalStopOnly);
        assert!(!state.effective_controls().speaker);
        assert!(state.connected());
        assert!(!stop.handle_error(&mut state, &event(json!("unrelated"))));
        state.apply(Action::Resume);
        assert!(state.effective_controls().speaker);
        assert_eq!(state.phase, Phase::Listening);
    }

    #[test]
    fn controls_survive_interrupt_and_hangup() {
        let mut state = State {
            phase: Phase::Listening,
            ..State::default()
        };
        for a in [
            Action::Mic,
            Action::Speaker,
            Action::Interrupt,
            Action::End,
            Action::Start,
        ] {
            state.apply(a);
        }
        assert_eq!(
            state.controls,
            Controls {
                mic: false,
                speaker: false
            }
        );
        assert_eq!(state.phase, Phase::Connecting);
    }
}
