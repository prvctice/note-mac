//! One opt-in virtual source. CoreMIDI is called only by the music worker.
//! The renderer, visual inbox, Link peers and web views never drive MIDI.
use note_native_audio::control::{Host, MidiOutEvent, DRUM_CHANNEL};
use serde_json::{json, Value};

const PORT: &str = "NOTE";
// The note bus permits 32 held voices plus one gate per drum pad. Fail
// closed if an owner ever loses its release and exceeds that contract.
const MAX_HELD: usize = 32 + note_core::drum_machine::PADS.len();

/// Do not feed the virtual source back into NOTE, including automatic
/// selection of the first keyboard on refresh/hotplug.
pub(super) fn own_source(name: &str) -> bool {
    cfg!(target_os = "macos") && (name == PORT || name == "NOTE NOTE")
}

type SendPacket = Box<dyn FnMut([u8; 3]) -> Result<(), String>>;

#[cfg(target_os = "macos")]
fn open(name: &str) -> Result<SendPacket, String> {
    use midir::os::unix::VirtualOutput;
    let mut source = midir::MidiOutput::new(PORT)
        .map_err(|e| format!("Could not start MIDI output: {e}"))?
        .create_virtual(name)
        .map_err(|e| format!("Could not create MIDI output: {e}"))?;
    Ok(Box::new(move |data| {
        source.send(&data).map_err(|e| e.to_string())
    }))
}

#[cfg(not(target_os = "macos"))]
fn open(_: &str) -> Result<SendPacket, String> {
    Err("The NOTE MIDI output requires macOS.".into())
}

#[derive(Clone, Copy)]
struct Held {
    voice: u32,
    channel: u8,
    key: u8,
}

#[derive(Default)]
pub(crate) struct MidiOut {
    port: Option<SendPacket>,
    held: Vec<Held>,
    messages: u64,
    notes: u64,
    error: Option<String>,
}

impl MidiOut {
    pub fn enabled(&self) -> bool {
        self.port.is_some()
    }

    pub fn status(&self) -> Value {
        json!({"enabled": self.enabled(), "port": PORT, "messages": self.messages,
               "notes": self.notes, "held": self.held.len(), "error": self.error})
    }

    pub fn set(&mut self, host: &mut Host, enabled: bool) -> Result<Value, String> {
        if enabled && self.port.is_none() {
            self.port = Some(open(PORT).inspect_err(|e| self.error = Some(e.clone()))?);
            self.messages = 0;
            self.notes = 0;
            self.error = None;
            host.set_midi_out(true);
        } else if !enabled {
            self.panic(host);
            host.set_midi_out(false);
            self.port = None;
        }
        Ok(self.status())
    }

    fn send(&mut self, data: [u8; 3]) -> Result<(), String> {
        if let Some(port) = self.port.as_mut() {
            port(data)?;
            self.messages = self.messages.saturating_add(1);
        }
        Ok(())
    }

    fn silence(&mut self, mask: u16) -> Result<(), String> {
        // Each physical key needs exactly one note-off, even if the
        // timeline and player played the same key on the same channel.
        let mut first = None;
        for i in (0..self.held.len()).rev() {
            let Held { channel, key, .. } = self.held[i];
            if mask & (1 << channel) == 0 {
                continue;
            }
            self.held.swap_remove(i);
            if self
                .held
                .iter()
                .any(|h| h.channel == channel && h.key == key)
            {
                continue;
            }
            if let Err(err) = self.send([0x80 | channel, key, 0]) {
                first.get_or_insert(err);
                let _ = self.send([0xb0 | channel, 123, 0]);
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// A release follows its original voice, even across a changed arm,
    /// song edit, or track move. A mono synth can share a voice across keys.
    fn edge(&mut self, event: MidiOutEvent) -> Result<(), String> {
        match event {
            MidiOutEvent::On {
                channel,
                key,
                velocity,
                voice,
            } => {
                if self
                    .held
                    .iter()
                    .any(|h| h.channel == channel && h.key == key)
                {
                    self.send([0x80 | channel, key, 0])?;
                    // A retrigger replaces the previous drum pulse. Its
                    // scheduled gate-off may arrive after this new attack.
                    if channel == DRUM_CHANNEL {
                        self.held.retain(|h| h.channel != channel || h.key != key);
                    }
                }
                if self.held.len() >= MAX_HELD {
                    return Err("Too many held MIDI keys.".into());
                }
                self.held.push(Held {
                    channel,
                    key,
                    voice,
                });
                self.send([0x90 | channel, key, velocity])?;
                self.notes = self.notes.saturating_add(1);
            }
            MidiOutEvent::Off { voice, key, drum } => {
                let Some(i) = self.held.iter().position(|h| {
                    h.key == key && h.voice == voice && (h.channel == DRUM_CHANNEL) == drum
                }) else {
                    return Ok(());
                };
                let channel = self.held[i].channel;
                if !self
                    .held
                    .iter()
                    .enumerate()
                    .any(|(j, h)| j != i && h.key == key && h.channel == channel)
                {
                    self.send([0x80 | channel, key, 0])?;
                }
                self.held.swap_remove(i);
            }
            MidiOutEvent::Silence(mask) => self.silence(mask)?,
            MidiOutEvent::Overflow => {
                self.silence(u16::MAX)?;
                self.error = Some("MIDI queue full. Released all outgoing notes.".into());
            }
        }
        Ok(())
    }

    pub fn pump(&mut self, host: &mut Host) {
        if self.port.is_none() {
            return;
        }
        while let Some(event) = host.next_midi_out() {
            if let Err(error) = self.edge(event) {
                // The DAW port must never take the local audio session down.
                self.panic(host);
                self.port = None;
                host.set_midi_out(false);
                self.error = Some(format!("MIDI output stopped: {error}"));
                return;
            }
        }
    }

    pub fn panic(&mut self, host: &mut Host) {
        host.discard_midi_out();
        if let Err(error) = self.silence(u16::MAX) {
            self.error = Some(error);
        }
    }
}

impl Drop for MidiOut {
    fn drop(&mut self) {
        let _ = self.silence(u16::MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_core::{
        drum_machine::{DrumEdit, Quantize},
        looper::Command,
    };
    use note_native_audio::render::{Renderer, BLOCK};
    use std::{cell::RefCell, rc::Rc};

    // Delivered wire packets. No hardware, Live session or system speakers.
    type Log = Rc<RefCell<Vec<[u8; 3]>>>;
    fn instrument() -> (Renderer, Host, MidiOut, Log) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_loop_tempo(120.).unwrap();
        let log = Log::default();
        let captured = log.clone();
        let mut output = MidiOut::default();
        output.port = Some(Box::new(move |packet| {
            captured.borrow_mut().push(packet);
            Ok(())
        }));
        host.set_midi_out(true);
        (renderer, host, output, log)
    }
    fn step(renderer: &mut Renderer, host: &mut Host, out: &mut MidiOut, seconds: f64) {
        let until = host.now() + seconds;
        while host.now() < until {
            renderer.output(&mut [0.; BLOCK * 2], 2, false);
            host.pump(host.now()).unwrap();
            out.pump(host);
        }
    }

    #[test]
    fn midi_only_silences_the_speaker_but_keeps_live_notes_and_releases() {
        use std::sync::atomic::Ordering;

        let (mut renderer, mut host, mut out, log) = instrument();
        let shared = host.port.shared.clone();
        // Exercise the device monitor gate in memory. The usual step() forces
        // silence independently of the speaker button and cannot test this.
        let mut render = |host: &mut Host, expect_silence: bool| {
            let mut pcm = [0.0f32; BLOCK * 2];
            for _ in 0..30 {
                renderer.output_to_device(&mut pcm, 2);
                host.pump(host.now()).unwrap();
                out.pump(host);
                if expect_silence {
                    assert!(pcm.iter().all(|&s| s == 0.0));
                }
            }
            pcm
        };

        shared.monitor_enabled.store(true, Ordering::Release);
        host.player_on_normalized(60, 0.5).unwrap();
        assert!(render(&mut host, false).iter().any(|s| s.abs() > 1e-5));
        shared.monitor_enabled.store(false, Ordering::Release);
        // Allow the normal monitor fade to finish with the key held.
        assert!(render(&mut host, false).iter().all(|&s| s == 0.0));
        assert_eq!(&*log.borrow(), &[[0x90, 60, 64]]);
        host.player_off(60).unwrap();
        host.player_on_normalized(67, 1.).unwrap();
        render(&mut host, true);
        assert_eq!(log.borrow().last(), Some(&[0x90, 67, 127]));

        // Switching back must resume the same held voice without a retrigger.
        shared.monitor_enabled.store(true, Ordering::Release);
        assert!(render(&mut host, false).iter().any(|s| s.abs() > 1e-5));
        host.player_off(67).unwrap();
        out.pump(&mut host);
        assert_eq!(
            &*log.borrow(),
            &[
                [0x90, 60, 64],
                [0x80, 60, 0],
                [0x90, 67, 127],
                [0x80, 67, 0]
            ]
        );
        assert!(out.held.is_empty());
    }

    #[test]
    fn empty_song_plays_the_keys_and_canvas_without_a_take_or_transport() {
        let (_r, mut host, mut out, log) = instrument();
        host.player_on(60, 0.7).unwrap();
        host.positioned_on(64, 0.5, Some(0.25), Some(0.2)).unwrap();
        out.pump(&mut host);
        assert_eq!(out.status()["held"], 2);
        host.player_off(60).unwrap();
        host.release_player().unwrap();
        out.pump(&mut host);
        assert_eq!(
            &*log.borrow(),
            &[[0x90, 60, 89], [0x90, 64, 64], [0x80, 60, 0], [0x80, 64, 0]]
        );
        assert!(host.loop_snapshot().unwrap().notes.is_empty());
        assert_eq!(out.status()["held"], 0);
        assert_eq!(out.status()["messages"], 4);
        assert_eq!(out.status()["notes"], 2);
        host.loop_command(Command::AddTrack).unwrap();
        host.loop_command(Command::Arm(1.)).unwrap();
        host.player_on_normalized(71, 1.).unwrap();
        out.pump(&mut host);
        assert_eq!(log.borrow().last(), Some(&[0x91, 71, 127]));
        out.set(&mut host, false).unwrap();
        assert_eq!(log.borrow().last(), Some(&[0x81, 71, 0]));
        assert_eq!(out.status()["enabled"], false);
        host.player_off(71).unwrap();
        assert!(host.next_midi_out().is_none());
    }

    #[test]
    fn due_loop_edges_have_separate_channels_and_obey_mixer_seek_wrapping_and_stop() {
        let (mut r, mut host, mut out, log) = instrument();
        let song = note_core::loop_format::sanitize(
            &json!({"version":2,"length":4,"layers":[
                {"track":0,"notes":[{"id":1,"beat":0.1,"midi":60,"duration":2,"velocity":0.7}]},
                {"track":5,"notes":[{"id":2,"beat":0,"midi":60,"duration":3,"velocity":0.6}]}
            ]}),
            note_core::config::TRACK_COUNT,
        )
        .unwrap();
        host.loop_command(Command::Load(song.into(), String::new()))
            .unwrap();
        host.loop_command(Command::Play).unwrap();
        step(&mut r, &mut host, &mut out, 0.025);
        assert_eq!(&*log.borrow(), &[[0x95, 60, 76]], "no lookahead attacks");
        host.loop_command(Command::Mute(0., true)).unwrap();
        step(&mut r, &mut host, &mut out, 0.1);
        host.loop_command(Command::Mute(0., false)).unwrap();
        host.loop_command(Command::Solo(0., true)).unwrap();
        out.pump(&mut host);
        assert_eq!(
            &*log.borrow(),
            &[[0x95, 60, 76], [0x85, 60, 0]],
            "mute and solo lift only affected keys"
        );
        host.loop_command(Command::Solo(0., false)).unwrap();
        // A seek *within* a sounding key intentionally retains it. Leave
        // both notes first, so a subsequent jump gets a fresh downbeat.
        host.loop_command(Command::Locate(3.5)).unwrap();
        host.loop_command(Command::Locate(0.)).unwrap();
        step(&mut r, &mut host, &mut out, 0.12);
        assert_eq!(out.held.len(), 2);
        host.loop_command(Command::Locate(3.5)).unwrap();
        step(&mut r, &mut host, &mut out, 0.03);
        assert!(out.held.is_empty(), "seek lifts old keys");
        step(&mut r, &mut host, &mut out, 0.35);
        assert_eq!(out.held.len(), 2, "next lap plays fresh attacks");
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut r, &mut host, &mut out, 0.3);
        assert!(out.held.is_empty());
        assert!(out.port.is_some(), "stop keeps routing enabled");
        let mut down = std::collections::BTreeSet::new();
        for &[status, key, _] in log.borrow().iter() {
            let pair = (status & 15, key);
            if status & 0xf0 == 0x90 {
                assert!(down.insert(pair));
            } else {
                assert!(down.remove(&pair));
            }
        }
        assert!(down.is_empty());
    }

    #[test]
    fn real_pads_and_sequenced_drums_use_channel_ten_and_retrigger_safely() {
        let (mut r, mut host, mut out, log) = instrument();
        for velocity in [1., 0.5] {
            host.drum_hit(42, velocity, Quantize::Off, 1., false)
                .unwrap();
            step(&mut r, &mut host, &mut out, 0.075);
        }
        assert_eq!(
            &*log.borrow(),
            &[[0x99, 42, 127], [0x89, 42, 0], [0x99, 42, 64]]
        );
        step(&mut r, &mut host, &mut out, 0.08);
        assert_eq!(log.borrow().last(), Some(&[0x89, 42, 0]));
        host.drum_edit(
            DrumEdit::Paint {
                pattern: 0,
                voice: 0,
                steps: vec![0, 4, 8, 12],
                on: true,
                velocity: None,
            },
            None,
        )
        .unwrap();
        host.loop_command(Command::Play).unwrap();
        step(&mut r, &mut host, &mut out, 1.53);
        host.loop_command(Command::Stop(String::new())).unwrap();
        out.pump(&mut host);
        for status in [0x99, 0x89] {
            assert_eq!(
                log.borrow()
                    .iter()
                    .filter(|p| p[0] == status && p[1] == 36)
                    .count(),
                4
            );
        }
        assert!(out.held.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires CoreMIDI, publishes a silent, process-specific source"]
    fn silent_virtual_port_discovery_and_teardown() {
        use std::{thread::sleep, time::Duration};
        let input = midir::MidiInput::new("NOTE port discovery test").unwrap();
        let name = format!("NOTE silent port test {}", std::process::id());
        let visible = || {
            input.ports().into_iter().any(|p| {
                input
                    .port_name(&p)
                    .is_ok_and(|s| s == name || s == format!("{PORT} {name}"))
            })
        };
        assert!(!visible());
        let port = open(&name).unwrap();
        for _ in 0..50 {
            if visible() {
                break;
            }
            sleep(Duration::from_millis(10));
        }
        assert!(visible());
        assert!(own_source("NOTE") && !own_source("NOTE Keyboard"));
        // Never send a note to consumers subscribed to all MIDI ports.
        drop(port);
        for _ in 0..50 {
            if !visible() {
                break;
            }
            sleep(Duration::from_millis(10));
        }
        assert!(!visible());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires CoreMIDI, directs packets exclusively to this test's destination"]
    fn core_midi_delivers_live_and_timeline_notes_to_an_isolated_destination() {
        use midir::os::unix::VirtualInput;
        use std::{
            sync::mpsc,
            thread::sleep,
            time::{Duration, SystemTime},
        };
        // Publishing *notes* on a source could trigger an armed DAW track
        // listening to all inputs. Only send to our unique, new destination.
        let name = format!(
            "NOTE sink {} {}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let sender = midir::MidiOutput::new("NOTE send test").unwrap();
        let find = || {
            sender.ports().into_iter().find(|p| {
                sender
                    .port_name(p)
                    .is_ok_and(|s| s == name || s == format!("NOTE receive test {name}"))
            })
        };
        assert!(find().is_none());
        let (tx, rx) = mpsc::sync_channel(16);
        let _destination = midir::MidiInput::new("NOTE receive test")
            .unwrap()
            .create_virtual(
                &name,
                move |_, packet, _| {
                    if let Ok(bytes) = <[u8; 3]>::try_from(packet) {
                        let _ = tx.try_send(bytes);
                    }
                },
                (),
            )
            .unwrap();
        for _ in 0..50 {
            if find().is_some() {
                break;
            }
            sleep(Duration::from_millis(10));
        }
        let port = find().expect("only connect to the fresh NOTE test destination");
        let mut connected = sender.connect(&port, "NOTE test output").unwrap();
        let (mut r, mut host, mut out, _) = instrument();
        out.port = Some(Box::new(move |bytes| {
            connected.send(&bytes).map_err(|e| e.to_string())
        }));
        host.positioned_on(60, 0.5, None, None).unwrap();
        host.player_off(60).unwrap();
        out.pump(&mut host);
        let doc = note_core::loop_format::sanitize(
            &json!({"version":2,"length":4,"layers":[
                {"track":3,"notes":[{"id":1,"beat":0,"midi":67,"duration":0.25,"velocity":1.}]}
            ]}),
            note_core::config::TRACK_COUNT,
        )
        .unwrap();
        host.loop_command(Command::Load(doc.into(), String::new()))
            .unwrap();
        host.loop_command(Command::Play).unwrap();
        step(&mut r, &mut host, &mut out, 0.3);
        for expected in [
            [0x90, 60, 64],
            [0x80, 60, 0],
            [0x93, 67, 127],
            [0x83, 67, 0],
        ] {
            assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), expected);
        }
        assert!(rx.try_recv().is_err());
        assert!(out.held.is_empty());
    }

    #[test]
    fn overlap_and_faults_leave_no_stranded_keys() {
        let (_r, mut host, mut out, log) = instrument();
        for voice in [1, 2] {
            out.edge(MidiOutEvent::On {
                channel: 0,
                key: 60,
                velocity: 95,
                voice,
            })
            .unwrap();
        }
        out.edge(MidiOutEvent::Off {
            key: 60,
            voice: 1,
            drum: false,
        })
        .unwrap();
        assert_eq!(log.borrow().len(), 3);
        out.edge(MidiOutEvent::Overflow).unwrap();
        assert_eq!(log.borrow().last(), Some(&[0x80, 60, 0]));
        assert!(out.held.is_empty());
        out.port = Some(Box::new(|_| Err("port failed".into())));
        host.player_on_normalized(65, 0.7).unwrap();
        out.pump(&mut host);
        assert!(out.port.is_none() && out.held.is_empty());
        assert!(out
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("port failed"));
        assert!(!host.stopped());
    }
}
