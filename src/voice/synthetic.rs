//! Test-only project transport. Never acquires a platform ADM or uses devices.
//!
//! Requires `#[cfg(test)] pub(crate) mod synthetic;` in voice.rs and the shared
//! `peer(factory, track)` and `negotiate(pc, rpc, project, before_remote)` helpers.
//! `open` consumes an already-open Server; only an explicitly invoked signed-in
//! test should call it. Unit tests below use neither a factory nor a connection.
//!
//! Safety relies on the pinned libwebrtc 0.5.1 / webrtc-sys 0.4.1 native source:
//! a fresh factory owns an AdmProxy whose constructor initializes only a
//! SyntheticAudioDevice. EnsurePlatformAdmCreated has one caller,
//! AcquirePlatformAdm. This helper never calls it, never shares its factory,
//! and never invokes device enumeration, selection, or ADM flag setters.
//! Recheck that invariant before upgrading either dependency. Native library
//! internals and a modified binary are outside this source-level guarantee.

#![cfg(test)]

use super::{Delegations, Event, Handoff, negotiate, peer};
use crate::{codex::Server, jobs};
use anyhow::{Context, Result, bail, ensure};
use async_channel::Receiver;
use futures_util::StreamExt;
use libwebrtc::{
    audio_frame::AudioFrame,
    audio_source::{AudioSourceOptions, native::NativeAudioSource},
    audio_stream::native::{NativeAudioStream, NativeAudioStreamOptions},
    audio_track::RtcAudioTrack,
    data_channel::DataChannel,
    media_stream_track::MediaStreamTrack,
    peer_connection::PeerConnection,
    peer_connection_factory::{PeerConnectionFactory, native::PeerConnectionFactoryExt},
};
use std::{
    borrow::Cow,
    collections::{HashSet, VecDeque},
    time::Duration,
};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{self, Instant, MissedTickBehavior},
};

const RATE: u32 = 48_000;
const FRAME: usize = 480;
const TICK: Duration = Duration::from_millis(10);
const LIFETIME: Duration = Duration::from_secs(120);
const MAX_WAIT: Duration = Duration::from_secs(30);
const MAX_REQUESTS: usize = 32;
const SIGNAL_FLOOR: u16 = 128;

/// Aggregate decoded remote PCM only. No PCM or transcripts are retained here.
/// Signal means magnitude above 128 (about -48 dBFS), not recognized speech.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) frames: u64,
    pub(crate) samples: u64,
    pub(crate) non_silent_frames: u64,
    pub(crate) non_silent_samples: u64,
    pub(crate) peak: u16,
}

impl Heard {
    fn record(&mut self, frame: &AudioFrame<'_>) -> Result<()> {
        ensure!(
            frame.sample_rate == RATE
                && frame.num_channels == 1
                && frame.samples_per_channel > 0
                && frame.data.len() == frame.samples_per_channel as usize,
            "Invalid synthetic receive format"
        );
        let signal = frame
            .data
            .iter()
            .filter(|sample| sample.unsigned_abs() > SIGNAL_FLOOR)
            .count() as u64;
        self.frames += 1;
        self.samples += frame.data.len() as u64;
        self.non_silent_frames += u64::from(signal > 0);
        self.non_silent_samples += signal;
        self.peak = self.peak.max(
            frame
                .data
                .iter()
                .map(|sample| sample.unsigned_abs())
                .max()
                .unwrap_or(0),
        );
        Ok(())
    }
}

/// Exact 10 ms frames, with a partial input frame zero-padded before silence.
struct PcmFrames {
    pcm: Vec<i16>,
    position: usize,
    silence: usize,
}

impl PcmFrames {
    fn new(pcm: Vec<i16>, trailing: Duration) -> Result<Self> {
        ensure!(
            !pcm.is_empty() && pcm.len() <= RATE as usize * 20,
            "Synthetic input must contain at most 20 seconds of mono 48 kHz PCM"
        );
        ensure!(
            (Duration::from_millis(500)..=Duration::from_secs(5)).contains(&trailing),
            "Synthetic trailing silence must be between 500 ms and 5 seconds"
        );
        Ok(Self {
            pcm,
            position: 0,
            silence: trailing.as_nanos().div_ceil(TICK.as_nanos()) as usize,
        })
    }
}

impl Iterator for PcmFrames {
    type Item = [i16; FRAME];

    fn next(&mut self) -> Option<Self::Item> {
        let mut frame = [0; FRAME];
        if self.position < self.pcm.len() {
            let end = (self.position + FRAME).min(self.pcm.len());
            frame[..end - self.position].copy_from_slice(&self.pcm[self.position..end]);
            self.position = end;
        } else if self.silence > 0 {
            self.silence -= 1;
        } else {
            return None;
        }
        Some(frame)
    }
}

pub(crate) struct SyntheticCall {
    pc: PeerConnection,
    channel: DataChannel,
    track: RtcAudioTrack,
    source: NativeAudioSource,
    events: Receiver<Event>,
    heard: watch::Receiver<Heard>,
    audio: Option<JoinHandle<()>>,
    pending: VecDeque<jobs::Request>,
    delegations: Delegations,
    awaiting: HashSet<String>,
    expires: Instant,
    closed: bool,
    // Keep our private, never-acquired factory alive until the peer is closed.
    _factory: PeerConnectionFactory,
}

impl SyntheticCall {
    /// Does not open Server, invoke tools, or dispatch project work itself.
    /// The supplied Server's existing answer path negotiates a project session.
    pub(crate) async fn open(rpc: Server, names: Vec<String>) -> Result<Self> {
        let factory = PeerConnectionFactory::default();
        // No internal queue: capture_frame synchronously forwards exactly 10 ms.
        let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 0);
        let track = factory.create_audio_track("synthetic-test", source.clone());
        track.set_enabled(false);
        let (pc, channel, events) = peer(&factory, &track)?;
        let (streams, incoming) = async_channel::bounded(1);
        let mut streams = Some(streams);
        pc.on_track(Some(Box::new(move |event| {
            if let MediaStreamTrack::Audio(track) = event.track {
                if let Some(streams) = streams.take() {
                    // Attach before set_remote_description can deliver audio.
                    let stream = NativeAudioStream::with_options(
                        track,
                        RATE as i32,
                        1,
                        NativeAudioStreamOptions {
                            queue_size_frames: Some(64),
                        },
                    );
                    let _ = streams.try_send(stream);
                }
            }
        })));
        let (updates, heard) = watch::channel(Heard::default());
        let stop_pc = pc.clone();
        let stop_channel = channel.clone();
        let stop_track = track.clone();
        let audio = tokio::spawn(async move {
            let _ = time::timeout(LIFETIME, async move {
                let Ok(mut stream) = incoming.recv().await else {
                    return;
                };
                while let Some(frame) = stream.next().await {
                    let mut next = *updates.borrow();
                    if next.record(&frame).is_err() || updates.send(next).is_err() {
                        return;
                    }
                }
            })
            .await;
            // Stop the peer on expiry or if its receive sink unexpectedly ends.
            stop_track.set_enabled(false);
            stop_channel.close();
            stop_pc.close();
        });
        // Construct the owner before awaiting, so cancellation also closes media.
        let mut call = Self {
            pc,
            channel,
            track,
            source,
            events,
            heard,
            audio: Some(audio),
            pending: VecDeque::new(),
            delegations: Delegations::new(true),
            awaiting: HashSet::new(),
            expires: Instant::now() + LIFETIME,
            closed: false,
            _factory: factory,
        };
        time::timeout(Duration::from_secs(25), async {
            negotiate(&call.pc, rpc, Some(names), || Ok(())).await?;
            loop {
                let event = call.events.recv().await?;
                if call.event(event)? {
                    break;
                }
            }
            ensure!(call.track.set_enabled(true), "Synthetic track unavailable");
            Ok::<_, anyhow::Error>(())
        })
        .await
        .context("Synthetic setup timed out")??;
        Ok(call)
    }

    /// Submit supplied PCM in real time, then 0.5 to 5 seconds of silence.
    /// Cancelling this future stops input immediately; there is no queued PCM.
    pub(crate) async fn play(&mut self, pcm: Vec<i16>, trailing: Duration) -> Result<()> {
        let mut frames = PcmFrames::new(pcm, trailing)?;
        let deadline = self.deadline(MAX_WAIT)?;
        time::timeout_at(deadline, async {
            let mut ticks = time::interval(TICK);
            // A slow executor must not send multiple frames in a catch-up burst.
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    event = self.events.recv() => { self.event(event?)?; }
                    _ = ticks.tick() => {
                        let Some(samples) = frames.next() else { return Ok(()); };
                        self.source.capture_frame(&AudioFrame {
                            data: Cow::Borrowed(&samples),
                            sample_rate: RATE,
                            num_channels: 1,
                            samples_per_channel: FRAME as u32,
                        }).await.context("Synthetic input failed")?;
                    }
                }
            }
        })
        .await
        .context("Synthetic input timed out")?
    }

    /// Pumps project delegation events; never starts the production job runner.
    pub(crate) async fn next_request(&mut self, within: Duration) -> Result<jobs::Request> {
        let deadline = self.deadline(within)?;
        time::timeout_at(deadline, async {
            loop {
                if let Some(request) = self.pending.pop_front() {
                    return Ok(request);
                }
                let event = self.events.recv().await?;
                self.event(event)?;
            }
        })
        .await
        .context("Synthetic request timed out")?
    }

    pub(crate) fn queued(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn reply(
        &mut self,
        request: &jobs::Request,
        text: &str,
        receipt: Option<crate::project_call::ReceiptCue>,
    ) -> Result<()> {
        self.deadline(MAX_WAIT)?;
        // As in call(), consume already queued input before handling the
        // result. Never carry speech during an approval into the next job.
        while let Ok(event) = self.events.try_recv() {
            self.event(event)?;
        }
        ensure!(
            self.pending.is_empty(),
            "A new request superseded the synthetic answer"
        );
        ensure!(
            self.awaiting.contains(&request.id),
            "Unknown or already answered synthetic request"
        );
        ensure!(
            !text.trim().is_empty() && text.len() <= 16_384,
            "Invalid synthetic reply length"
        );
        self.channel
            .send(
                &serde_json::to_vec(&jobs::append(&request.id, text))?,
                false,
            )
            .context("Synthetic reply failed")?;
        self.awaiting.remove(&request.id);
        self.delegations.replied(receipt);
        Ok(())
    }

    pub(crate) fn heard(&self) -> Heard {
        *self.heard.borrow()
    }

    /// Take `after = heard()` before reply to exclude already-counted audio.
    /// Frames still in flight can belong to an earlier utterance. Only decoded
    /// sink frames can satisfy this; transcript events cannot.
    pub(crate) async fn wait_heard(&mut self, after: Heard, within: Duration) -> Result<Heard> {
        let deadline = self.deadline(within)?;
        time::timeout_at(deadline, async {
            loop {
                let heard = self.heard();
                if heard.non_silent_samples > after.non_silent_samples {
                    return Ok(heard);
                }
                tokio::select! {
                    event = self.events.recv() => { self.event(event?)?; }
                    changed = self.heard.changed() => {
                        changed.context("Synthetic receive stream ended")?;
                    }
                }
            }
        })
        .await
        .context("Synthetic audio timed out")?
    }

    /// Leave room for a response before talking over the next word. WebRTC
    /// may stop delivering frames between utterances. Use the elapsed time
    /// without new energy rather than expecting a fixed number of zeroes.
    pub(crate) async fn wait_for_pause(&mut self, within: Duration) -> Result<()> {
        let deadline = self.deadline(within)?;
        let mut heard = self.heard();
        let mut pause = Instant::now() + Duration::from_millis(1100);
        time::timeout_at(deadline, async {
            loop {
                tokio::select! {
                    event=self.events.recv()=> {self.event(event?)?;}
                    changed=self.heard.changed()=>{
                        changed.context("Synthetic audio receiver stopped")?;
                        let latest=self.heard();
                        if latest.non_silent_samples!=heard.non_silent_samples {
                            pause=Instant::now()+Duration::from_millis(1100);
                        }
                        heard=latest;
                    }
                    _=time::sleep_until(pause)=>return Ok(()),
                }
            }
        })
        .await
        .context("No pause in the synthetic response")?
    }

    /// Explicit close also waits for the sink task to release its native stream.
    pub(crate) async fn close(mut self) -> Result<Heard> {
        self.close_media();
        if let Some(audio) = self.audio.take() {
            audio.abort();
            if let Err(error) = audio.await {
                ensure!(error.is_cancelled(), "Synthetic receive task failed");
            }
        }
        Ok(self.heard())
    }

    fn deadline(&self, within: Duration) -> Result<Instant> {
        ensure!(
            !self.closed && Instant::now() < self.expires,
            "Synthetic call ended"
        );
        ensure!(
            !within.is_zero() && within <= MAX_WAIT,
            "Synthetic wait must be greater than zero and at most 30 seconds"
        );
        Ok((Instant::now() + within).min(self.expires))
    }

    fn event(&mut self, event: Event) -> Result<bool> {
        match event {
            Event::Open => return Ok(true),
            Event::Closed => bail!("Synthetic call disconnected"),
            Event::Live(value) => match value["type"].as_str() {
                Some("error" | "session.closed") => bail!("Synthetic live session failed"),
                Some("input_transcript.added") => self.delegations.transcript(&value, true),
                Some("delegation.created") => {
                    let job = self.delegations.route(&value);
                    ensure!(
                        self.delegations.seen.len() <= MAX_REQUESTS,
                        "Too many synthetic requests"
                    );
                    match job {
                        Handoff::Dispatch(request) => {
                            self.awaiting.insert(request.id.clone());
                            self.pending.push_back(request);
                        }
                        Handoff::Acknowledge(reply) => {
                            self.channel
                                .send(&serde_json::to_vec(&reply)?, false)
                                .context("Synthetic acknowledgement failed")?;
                        }
                        Handoff::Ignore => {}
                    }
                }
                _ => {}
            },
        }
        Ok(false)
    }

    fn close_media(&mut self) {
        if !self.closed {
            self.closed = true;
            self.track.set_enabled(false);
            self.pc.on_track(None);
            self.channel.on_message(None);
            self.channel.on_state_change(None);
            self.pc.on_connection_state_change(None);
            self.channel.close();
            self.pc.close();
            self.events.close();
        }
    }
}

impl Drop for SyntheticCall {
    fn drop(&mut self) {
        self.close_media();
        if let Some(audio) = self.audio.take() {
            audio.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_pcm_then_pads_and_appends_full_silence() {
        let input = (0..FRAME + 3).map(|i| i as i16 - 240).collect::<Vec<_>>();
        let output = PcmFrames::new(input.clone(), Duration::from_millis(501))
            .unwrap()
            .flatten()
            .collect::<Vec<_>>();
        assert_eq!(&output[..input.len()], &input);
        assert_eq!(output.len(), (2 + 51) * FRAME);
        assert!(output[input.len()..].iter().all(|sample| *sample == 0));
    }

    #[test]
    fn rejects_empty_oversized_and_unbounded_input() {
        let silence = Duration::from_secs(1);
        assert!(PcmFrames::new(vec![], silence).is_err());
        assert!(PcmFrames::new(vec![0; RATE as usize * 20 + 1], silence).is_err());
        assert!(PcmFrames::new(vec![1], Duration::ZERO).is_err());
        assert!(PcmFrames::new(vec![1], Duration::MAX).is_err());
    }

    #[test]
    fn decoded_audio_counts_signal_without_abs_overflow() {
        let mut heard = Heard::default();
        let mut frame = AudioFrame {
            data: Cow::Borrowed(&[0, 128, -128, 129, -129, i16::MIN]),
            sample_rate: RATE,
            num_channels: 1,
            samples_per_channel: 6,
        };
        heard.record(&frame).unwrap();
        assert_eq!(heard.frames, 1);
        assert_eq!(heard.samples, 6);
        assert_eq!(heard.non_silent_frames, 1);
        assert_eq!(heard.non_silent_samples, 3);
        assert_eq!(heard.peak, 32_768);
        frame.data = Cow::Borrowed(&[0; 6]);
        heard.record(&frame).unwrap();
        assert_eq!(heard.frames, 2);
        assert_eq!(heard.non_silent_frames, 1);
        let before = heard;
        frame.sample_rate = 16_000;
        assert!(heard.record(&frame).is_err());
        assert_eq!(heard, before);
        frame.sample_rate = RATE;
        frame.samples_per_channel = 5;
        assert!(heard.record(&frame).is_err());
        assert_eq!(heard, before);
    }
}
