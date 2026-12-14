//! A stream borrows the prepared renderer and returns it when its callback is
//! destroyed. The callback owns it exclusively: no shared mutable graph, lock,
//! allocation or second render clock is needed during rendering or return.
use crate::render::Renderer;
use rtrb::{Consumer, Producer, RingBuffer};
use std::ops::{Deref, DerefMut};

pub(super) struct Lease {
    renderer: Option<Renderer>,
    returned: Producer<Renderer>,
}
pub(super) struct Returned(Consumer<Renderer>);

pub(super) fn lend(renderer: Renderer) -> (Lease, Returned) {
    let (returned, receiver) = RingBuffer::new(1);
    (
        Lease {
            renderer: Some(renderer),
            returned,
        },
        Returned(receiver),
    )
}
impl Deref for Lease {
    type Target = Renderer;
    fn deref(&self) -> &Renderer {
        // Only Drop takes this value; no caller can empty a live lease.
        self.renderer.as_ref().unwrap()
    }
}
impl DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Renderer {
        self.renderer.as_mut().unwrap()
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(mut renderer) = self.renderer.take() {
            if let Some(send) = renderer.send_gate() {
                send.disconnect();
            }
            // Private, single-use producer; one reserved slot and exactly one
            // return. No second producer or earlier enqueue can fill the slot.
            let _ = self.returned.push(renderer);
        }
    }
}
impl Returned {
    pub(super) fn take(&mut self) -> Option<Renderer> {
        self.0.pop().ok()
    }
    pub(super) fn reclaim(&mut self) -> Result<Renderer, String> {
        // Ordinary stream-control thread only. Some backends finish destroying
        // their callback on a delivery thread after the stream handle is dropped.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        loop {
            if let Some(renderer) = self.take() {
                return Ok(renderer);
            }
            if self.0.is_abandoned() || std::time::Instant::now() >= deadline {
                return Err("The audio stream did not return its renderer.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{control::Host, render::BLOCK};
    use std::sync::atomic::Ordering;

    #[test]
    fn stream_return_keeps_the_same_clock_port_live_voice_and_history() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let shared = port.shared.clone();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.loop_command(note_core::looper::Command::Record)
            .unwrap();
        host.player_on(60, 0.7).unwrap();
        let (mut stream, mut returned) = lend(renderer);
        let mut output = [0.0f32; BLOCK * 2];
        for i in 0..16 {
            stream.output(&mut output, 2, false);
            host.pump(i as f64 * BLOCK as f64 / 48000.0).unwrap();
        }
        host.player_off(60).unwrap();
        host.loop_command(note_core::looper::Command::Stop(String::new()))
            .unwrap();
        host.player_on(67, 0.7).unwrap();
        let before = host.snapshot();
        assert!(before.looper.as_ref().unwrap().can_undo);
        let frame = shared.frame.load(Ordering::Acquire);
        assert!(
            returned.take().is_none(),
            "Live stream keeps exclusive ownership"
        );
        drop(stream);
        assert!(shared.alive.load(Ordering::Acquire));
        let renderer = returned.reclaim().unwrap();
        assert!(
            returned.take().is_none(),
            "Each stream returns exactly once"
        );
        let (mut next_stream, mut next_return) = lend(renderer);
        next_stream.output(&mut output, 1, false);
        host.pump(0.2).unwrap();
        assert_eq!(
            shared.frame.load(Ordering::Acquire),
            frame + (BLOCK * 2) as u64
        );
        let after = host.snapshot();
        assert_eq!(after.held, before.held);
        assert_eq!(after.settings_revision, before.settings_revision);
        assert_eq!(
            after.looper.as_ref().unwrap().revision,
            before.looper.as_ref().unwrap().revision
        );
        assert!(after.looper.as_ref().unwrap().can_undo);
        assert_eq!(shared.fault.load(Ordering::Acquire), 0);
        host.stop("renderer-return-test").unwrap();
        drop(next_stream);
        drop(next_return.reclaim().unwrap());
        assert!(!shared.alive.load(Ordering::Acquire));
        host.after_device_drop().unwrap();
    }

    #[test]
    fn failed_stream_construction_can_return_the_graph_before_any_callback() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let (stream, mut returned) = lend(renderer);
        let failed_builder = |callback: Lease| -> Result<(), ()> {
            drop(callback);
            Err(())
        };
        assert!(failed_builder(stream).is_err());
        assert!(port.shared.alive.load(Ordering::Acquire));
        drop(returned.reclaim().unwrap());
        assert!(!port.shared.alive.load(Ordering::Acquire));
    }
}
