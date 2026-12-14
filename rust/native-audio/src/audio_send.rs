//! One opt-in copy of the music bus for an external audio sender.
//!
//! The existing capture queue carries the desktop's limited stereo master,
//! including monitored track inputs, before local monitor volume, metronome
//! and the diagnostic tone. Only the control thread copies and converts it.
//! The callback publishes a frame range *after* its final safety check: no
//! sender, network, allocation, blocking or additional mixing on that thread.
use crate::{
    audio_input::{clock::SeqCell, mono_ns, AnchorCell},
    control::Host,
    lifecycle::Lifecycle,
    render::{Pcm, Renderer, Shared, BLOCK},
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

const CAPACITY: usize = 32;
const MAX_AGE_NS: u64 = 60_000_000;

/// The first frame is audible at `at_ns`, on `audio_input::mono_ns()`'s clock.
/// Only the first `frames * 2` samples are valid. Signed stereo, L then R.
pub struct TapBlock {
    pub at_ns: u64,
    pub rate: u32,
    pub frames: usize,
    pub samples: [i16; BLOCK * 2],
}

struct Packet {
    frame: u64,
    block: TapBlock,
}

struct Device {
    shared: Arc<Shared>,
    life: Lifecycle,
    anchor: Arc<AnchorCell>,
    // [first valid frame, exclusive end, stop revision, lifecycle epoch]
    allowed: SeqCell<4>,
}

pub(crate) struct RenderGate {
    device: Arc<Device>,
    previous: Option<(u64, u64, u64)>,
    first: u64,
}

impl RenderGate {
    /// No external delivery of a block rendered offline, during a device
    /// transfer or with a late, failed or stopped output. Local monitor mute
    /// alone is intentionally independent of this destination.
    pub(crate) fn finish(
        &mut self,
        frames: u32,
        rate: u32,
        elapsed: Duration,
        routes: u64,
        lost: bool,
    ) {
        let device = &self.device;
        let end = device.shared.frame.load(Ordering::Acquire);
        let cut = device.life.cut_revision();
        let Some(epoch) = device.life.render_epoch() else {
            self.disconnect();
            return;
        };
        let revision = (cut, epoch, routes);
        if lost
            || frames == 0
            || rate == 0
            || elapsed.as_secs_f64() * f64::from(rate) > 2.0 * f64::from(frames)
            || device.life.output_cut()
            || device.life.monitor_notice().is_some()
            || device.shared.fault().is_some()
        {
            self.disconnect();
            return;
        }
        if self.previous != Some(revision) {
            // A new lease can follow a period of disconnected offline
            // rendering. Start at the new callback, never at the old clock.
            self.first = end.saturating_sub(u64::from(frames));
            self.previous = Some(revision);
        }
        device.allowed.write([self.first, end, cut, epoch]);
    }

    pub(crate) fn disconnect(&mut self) {
        self.previous = None;
        self.device.allowed.write([0; 4]);
    }
}

pub(crate) struct Control {
    device: Arc<Device>,
    sender: Option<Sender>,
}

struct Sender {
    out: Producer<Packet>,
    first: u64,
    dropped: Arc<AtomicU64>,
}

/// Called only by an interactive, non-hard-muted device owner, before the
/// renderer is lent out. Finite renders and hard-muted QA cannot opt in.
pub(crate) fn attach(
    host: &mut Host,
    renderer: &mut Renderer,
    anchor: Arc<AnchorCell>,
    life: Lifecycle,
) {
    let device = Arc::new(Device {
        shared: host.port.shared.clone(),
        anchor,
        life,
        allowed: SeqCell::new(),
    });
    *renderer.send_gate() = Some(RenderGate {
        device: device.clone(),
        previous: None,
        first: 0,
    });
    host.audio_send = Some(Box::new(Control {
        device,
        sender: None,
    }));
}

impl Host {
    /// Return a unique, movable consumer. No stream opens by default.
    pub fn enable_audio_tap(&mut self) -> Result<AudioTap, String> {
        if self.stopped() {
            return Err("The audio session has ended.".into());
        }
        let control = self
            .audio_send
            .as_mut()
            .ok_or("Audio send needs a live output device.")?;
        if control
            .sender
            .as_ref()
            .is_some_and(|s| !s.out.is_abandoned())
        {
            return Err("Audio send is already active.".into());
        }
        let (out, queue) = RingBuffer::new(CAPACITY);
        let dropped = Arc::new(AtomicU64::new(0));
        let shared = &control.device.shared;
        let capture_start = shared.capture_dropped.load(Ordering::Acquire);
        // The callback enqueues before publishing each chunk's new frame.
        // Exclude the entire in-flight callback as well as its queued prefix.
        let in_flight_end = control.device.anchor.read().map_or(0, |clock| {
            clock
                .frame
                .saturating_add(u64::from(shared.callback_frames.load(Ordering::Acquire)))
        });
        control.sender = Some(Sender {
            out,
            first: shared.frame.load(Ordering::Acquire).max(in_flight_end),
            dropped: dropped.clone(),
        });
        Ok(AudioTap {
            queue,
            dropped,
            device: control.device.clone(),
            capture_start,
        })
    }

    /// Abandon even queued blocks immediately. A subsequent enable uses
    /// a fresh ring, so an old worker can never receive the new stream.
    pub fn disable_audio_tap(&mut self) {
        if let Some(control) = self.audio_send.as_mut() {
            control.sender = None;
        }
    }
}

impl Control {
    pub(crate) fn push(&mut self, pcm: &Pcm) {
        let Some(sender) = self.sender.as_mut() else {
            return;
        };
        if sender.out.is_abandoned() {
            self.sender = None;
            return;
        }
        if pcm.frame < sender.first
            || pcm.len == 0
            || self.device.life.output_cut()
            || self.device.life.monitor_notice().is_some()
            || self.device.life.render_epoch().is_none()
        {
            return;
        }
        let drop_block = || {
            sender.dropped.fetch_add(pcm.len as u64, Ordering::Relaxed);
        };
        let Some(anchor) = self.device.anchor.read().filter(|a| a.rate != 0) else {
            drop_block();
            return;
        };
        let offset = (i128::from(pcm.frame) - i128::from(anchor.frame)) * 1_000_000_000
            / i128::from(anchor.rate);
        let at = i128::from(anchor.mono_ns) + i128::from(anchor.playback_ns)
            - i128::from(anchor.callback_ns)
            + offset;
        let Ok(at_ns) = u64::try_from(at) else {
            drop_block();
            return;
        };
        let mut block = TapBlock {
            at_ns,
            rate: anchor.rate,
            frames: pcm.len,
            samples: [0; BLOCK * 2],
        };
        for i in 0..pcm.len {
            let (l, r) = (pcm.left[i], pcm.right[i]);
            // Drop the whole damaged block, never just its bad suffix.
            if !l.is_finite() || !r.is_finite() || l.abs() >= 0.9999 || r.abs() >= 0.9999 {
                drop_block();
                return;
            }
            block.samples[2 * i] = (l * 32767.0).round() as i16;
            block.samples[2 * i + 1] = (r * 32767.0).round() as i16;
        }
        if sender
            .out
            .push(Packet {
                frame: pcm.frame,
                block,
            })
            .is_err()
        {
            drop_block();
        }
    }
}

/// Sender-thread endpoint. Dropping it stops forwarding on the next pump.
pub struct AudioTap {
    queue: Consumer<Packet>,
    device: Arc<Device>,
    dropped: Arc<AtomicU64>,
    capture_start: u64,
}
impl AudioTap {
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed).saturating_add(
            self.device
                .shared
                .capture_dropped
                .load(Ordering::Relaxed)
                .saturating_sub(self.capture_start),
        )
    }

    /// Nonblocking. A slow sender skips stale blocks instead of playing
    /// through a backlog. The callback may still be validating the head.
    pub fn pop(&mut self) -> Option<TapBlock> {
        for _ in 0..self.queue.slots() {
            let device = &self.device;
            let [first, end, cut, epoch] = device.allowed.read()?;
            if self.queue.is_abandoned()
                || device.life.output_cut()
                || device.life.monitor_notice().is_some()
                || device.shared.fault().is_some()
                || device.life.cut_revision() != cut
                || device.life.render_epoch() != Some(epoch)
            {
                return None;
            }
            let head = self.queue.peek().ok()?;
            if head.frame.saturating_add(head.block.frames as u64) > end {
                return None;
            }
            let packet = self.queue.pop().ok()?;
            if packet.frame < first || mono_ns().saturating_sub(packet.block.at_ns) > MAX_AGE_NS {
                self.dropped
                    .fetch_add(packet.block.frames as u64, Ordering::Relaxed);
                continue;
            }
            return Some(packet.block);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_send_is_bounded_and_excludes_bad_late_and_disconnected_output() {
        const RATE: u32 = 44100;
        let (mut renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, None).unwrap();
        let anchor = renderer.take_tracks().unwrap().anchor;
        attach(
            &mut host,
            &mut renderer,
            anchor.clone(),
            Lifecycle::default(),
        );
        let mut tap = host.enable_audio_tap().unwrap();
        let control = host.audio_send.as_mut().unwrap();
        let gate = renderer.send_gate().as_mut().unwrap();
        let mut pcm = Pcm {
            frame: 0,
            len: BLOCK,
            left: [0.5; BLOCK],
            right: [-0.25; BLOCK],
            meters: None,
        };
        anchor.write(0, 0, 0, mono_ns(), RATE);
        for bad in [f32::NAN, f32::INFINITY, -1.0, 1.2] {
            pcm.right[BLOCK - 1] = bad;
            control.push(&pcm);
        }
        assert_eq!(tap.dropped(), 4 * BLOCK as u64);
        assert_eq!(tap.queue.slots(), 0);
        pcm.right[BLOCK - 1] = -0.25;
        let mut submit = |elapsed: Duration, routes, lost| {
            anchor.write(pcm.frame, 0, 0, mono_ns(), RATE);
            control.push(&pcm);
            pcm.frame += BLOCK as u64;
            host.port.shared.frame.store(pcm.frame, Ordering::Release);
            gate.finish(BLOCK as u32, RATE, elapsed, routes, lost);
        };
        submit(Duration::ZERO, 0, false);
        submit(Duration::from_secs(1), 0, false);
        assert!(tap.pop().is_none());
        submit(Duration::ZERO, 0, false);
        submit(Duration::ZERO, 1, false);
        let b = tap.pop().unwrap();
        assert_eq!((b.frames, b.rate), (BLOCK, RATE));
        assert_eq!(&b.samples[0..2], &[16384, -8192]);
        assert!(tap.pop().is_none());
        assert_eq!(tap.dropped(), 7 * BLOCK as u64);
        submit(Duration::ZERO, 1, true);
        assert!(tap.pop().is_none());
        for _ in 0..CAPACITY + 2 {
            submit(Duration::ZERO, 2, false);
        }
        assert_eq!(tap.queue.slots(), CAPACITY);
        assert_eq!(tap.dropped(), 10 * BLOCK as u64);
        drop(tap);
        let mut fresh = host.enable_audio_tap().unwrap();
        assert_eq!(fresh.dropped(), 0);
        assert!(fresh.pop().is_none());
    }
}
