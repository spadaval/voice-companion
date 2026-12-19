use crate::codex::Signaling;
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
    Mic,
    Speaker,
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
            Phase::Listening | Phase::Hearing | Phase::Speaking
        )
    }
    pub fn active(&self) -> bool {
        self.connected() || self.phase == Phase::Connecting
    }
    fn apply(&mut self, action: Action) {
        match action {
            Action::Start | Action::Interrupt => {
                self.phase = Phase::Connecting;
                self.error = None;
            }
            Action::End => {
                self.phase = Phase::Ready;
                self.error = None;
            }
            Action::Mic => self.controls.mic = !self.controls.mic,
            Action::Speaker => self.controls.speaker = !self.controls.speaker,
        }
    }
}

// There is only one media owner. A reset drops the old connection (and all
// of its event receivers) before setting up a new one.
pub async fn run(actions: Receiver<Action>, states: Sender<State>) {
    let mut state = State::default();
    loop {
        if !state.active() {
            let Ok(action) = actions.recv().await else {
                return;
            };
            state.apply(action);
            if states.send(state).await.is_err() {
                return;
            }
            continue;
        }
        let result = call(&actions, &states, &mut state).await;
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
fn device(key: &str, count: i16, name: impl Fn(u16) -> String) -> Result<u16> {
    let Some(wanted) = std::env::var_os(key) else {
        return Ok(0);
    };
    let mut matches = (0..count.max(0) as u16).filter(|&i| name(i) == wanted.to_string_lossy());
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

    async fn open() -> Result<Self> {
        let f = PeerConnectionFactory::default();
        ensure!(f.acquire_platform_adm(), "Audio unavailable");
        let audio = Audio(f);
        let f = &audio.0;
        f.set_adm_recording_enabled(false);
        f.set_adm_playout_enabled(false);
        ensure!(
            f.recording_devices() > 0
                && f.set_recording_device(device("COMPANION_MIC", f.recording_devices(), |i| f
                    .recording_device_name(i))?),
            "No microphone"
        );
        ensure!(
            f.playout_devices() > 0
                && f.set_playout_device(device("COMPANION_SPEAKER", f.playout_devices(), |i| f
                    .playout_device_name(i))?),
            "No speaker"
        );
        let rpc = Signaling::open().await?;
        let pc = f.create_peer_connection(Default::default())?;
        let track = f.create_device_audio_track("microphone");
        track.set_enabled(false);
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
        let call = Self {
            pc,
            channel,
            track,
            audio,
            events,
        };
        call.verify_silent()?;
        let offer = call
            .pc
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
        call.pc.set_local_description(offer).await?;
        let answer = rpc.answer(sdp).await?;
        ensure!(
            answer.contains("a=sendrecv") && answer.contains("opus/48000"),
            "Voice not negotiated"
        );
        call.verify_silent()?;
        call.pc
            .set_remote_description(SessionDescription::parse(&answer, SdpType::Answer)?)
            .await?;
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

// No worker or tools in the voice prototype. Resolve handoffs explicitly so
// Live doesn't wait for the detached Codex process or claim an action ran.
fn handoff(v: &Value, seen: &mut HashSet<String>) -> Option<Value> {
    let id = v["item"]["id"].as_str()?;
    if !seen.insert(id.to_owned()) {
        return None;
    }
    Some(
        json!({"type":"delegation.context.append","delegation_item_id":id,
        "channel":"speakable","content":[{"type":"input_text","text":
        "Voice only. No external action was performed. Answer directly from your own knowledge if possible. Otherwise say that tools are not connected yet."}]}),
    )
}

async fn call(
    actions: &Receiver<Action>,
    states: &Sender<State>,
    state: &mut State,
) -> Result<Option<Action>> {
    let connecting = time::timeout(Duration::from_secs(25), Call::open());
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
                Some(Action::Start | Action::Interrupt) => continue,
            },
            result = &mut connecting => break result.context("Setup timed out")??,
        }
    };
    call.controls(state.controls)?;
    state.phase = Phase::Listening;
    states.send(*state).await?;
    let mut seen = HashSet::new();
    let mut quiet = Instant::now();
    loop {
        let previous = *state;
        tokio::select! {
            biased;
            a=actions.recv()=>match a.ok(){
                Some(a @ (Action::Mic|Action::Speaker))=>{state.apply(a);call.controls(state.controls)?;},
                Some(Action::Start)=>continue,
                other=>return Ok(other)
            },
            e=call.events.recv()=>match e?{
                Event::Closed=>bail!("Voice disconnected"),
                Event::Open=>(),
                Event::Live(v)=>match v["type"].as_str().unwrap_or_default(){
                    "error"=>bail!("Live error"),
                    "session.closed"=>bail!("Live session closed"),
                    "delegation.created"=>if let Some(message)=handoff(&v,&mut seen){
                        call.channel.send(&serde_json::to_vec(&message)?,false).context("Voice disconnected")?;
                    },
                    "input_transcript.added"|"output_transcript.added"=>{
                        state.phase=if v["type"]=="input_transcript.added"{Phase::Hearing}else{Phase::Speaking};
                        quiet=Instant::now()+Duration::from_millis(1100);
                    },
                    _=>()
                }
            },
            _=time::sleep_until(quiet), if matches!(state.phase,Phase::Speaking|Phase::Hearing)=>state.phase=Phase::Listening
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
        for action in [Action::Start, Action::Interrupt, Action::Mic, Action::End] {
            tx.try_send(action).unwrap();
        }
        let mut state = State {
            phase: Phase::Connecting,
            ..State::default()
        };
        assert!(matches!(
            call(&rx, &states, &mut state).await.unwrap(),
            Some(Action::End)
        ));
        assert!(!updates.try_recv().unwrap().controls.mic);
        assert!(updates.is_empty());
    }
    #[test]
    fn controls_survive_interrupt_and_hangup() {
        let mut state = State::default();
        for a in [
            Action::Start,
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
    #[test]
    fn handoff_is_answered_once_per_id() {
        let mut seen = HashSet::new();
        let event = json!({"item":{"id":"task1"}});
        assert_eq!(
            handoff(&event, &mut seen).unwrap()["delegation_item_id"],
            "task1"
        );
        assert!(handoff(&event, &mut seen).is_none());
        assert!(handoff(&json!({}), &mut seen).is_none());
    }
}
