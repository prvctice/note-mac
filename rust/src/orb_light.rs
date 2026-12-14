//! Constellation's analytical centre light. Consumes the existing visual voice
//! values; it owns neither note identities nor a second voice bank. The fixed
//! scratch state and packet are reused on every frame, outside the audio thread.
use crate::constellation_voices::{Voice, VOICE_COUNT};
use std::{cell::RefCell, collections::BTreeMap, f64::consts::PI};
pub const LIGHT_COUNT: usize = 4;
pub const PACKET_LEN: usize = 85;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uniforms {
    pub bands: [[f64; 3]; 8],
    pub pole: [f64; 3],
    pub tint: [f64; 3],
    pub pulse: [f64; 3],
    pub yaw: f64,
    pub tilt: f64,
    pub pattern_from: f64,
    pub pattern_to: f64,
    pub morph: f64,
    pub light_directions: [[f64; 3]; LIGHT_COUNT],
    pub light_colors: [[f64; 3]; LIGHT_COUNT],
}
impl Default for Uniforms {
    fn default() -> Self {
        Self {
            bands: [[1.0; 3]; 8],
            pole: [1.0, 0.6, 0.9],
            tint: [1.0; 3],
            pulse: [0.0; 3],
            yaw: 0.0,
            tilt: 0.0,
            pattern_from: 0.0,
            pattern_to: 0.0,
            morph: 1.0,
            light_directions: [[0.0, 1.0, 0.0]; LIGHT_COUNT],
            light_colors: [[0.0; 3]; LIGHT_COUNT],
        }
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Motion {
    pub nod: f64,
    pub turn: f64,
    pub pulse: f64,
}
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f64,
    v: f64,
}
impl Spring {
    fn step(&mut self, target: f64, dt: f64, k: f64) -> f64 {
        let c = 2.0 * k.sqrt();
        self.v += (k * (target - self.x) - c * self.v) * dt;
        self.x += self.v * dt;
        self.x
    }
}
#[derive(Clone, Copy, Default)]
struct Frame {
    time: f64,
    dt: f64,
    cy: f64,
    sy: f64,
    ct: f64,
    st: f64,
    nod_drive: f64,
    turn_drive: f64,
    total: f64,
    color: [f64; 3],
    cap: f64,
    index: usize,
    age: f64,
    amp: f64,
    view: [f64; 3],
    crest: f64,
    held: bool,
    energy: f64,
}
#[derive(Default)]
pub struct OrbLight {
    uniforms: Uniforms,
    motion: Motion,
    nod: Spring,
    turn: Spring,
    energy: [f32; VOICE_COUNT],
    selected: [i32; LIGHT_COUNT],
    frame: Frame,
}
fn minimum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.min(b)
    }
}
fn maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.max(b)
    }
}
fn clamp(x: f64, low: f64, high: f64) -> f64 {
    minimum(maximum(x, low), high)
}
impl OrbLight {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn uniforms(&self) -> &Uniforms {
        &self.uniforms
    }
    pub fn motion(&self) -> Motion {
        self.motion
    }
    pub fn energies(&self) -> &[f32; VOICE_COUNT] {
        &self.energy
    }
    pub fn selected(&self) -> &[i32; LIGHT_COUNT] {
        &self.selected
    }
    pub fn set_palette(&mut self, colors: [[f64; 3]; 8], pole: Option<[f64; 3]>) {
        self.uniforms.bands = colors;
        self.uniforms.pole = pole.unwrap_or(colors[0]);
    }
    pub fn set_tint(&mut self, tint: Option<[f64; 3]>) {
        if let Some(tint) = tint {
            self.uniforms.tint = tint;
        }
    }
    pub fn set_pattern(&mut self, from: f64, to: f64, morph: f64) {
        let m = clamp(morph, 0.0, 1.0);
        self.uniforms.pattern_from = from;
        self.uniforms.pattern_to = to;
        self.uniforms.morph = if from == to {
            0.0
        } else {
            m * m * (3.0 - 2.0 * m)
        };
    }
    fn begin(&mut self, time: f64, dt: f64, yaw: f64, tilt: f64) {
        self.uniforms.yaw = yaw;
        self.uniforms.tilt = tilt;
        self.frame = Frame {
            time,
            dt,
            cy: yaw.cos(),
            sy: yaw.sin(),
            ct: tilt.cos(),
            st: tilt.sin(),
            ..Frame::default()
        };
    }
    fn onset(&mut self, index: usize, onset: f64) -> bool {
        self.energy[index] = 0.0;
        self.frame.index = index;
        self.frame.age = self.frame.time - onset;
        self.frame.age.is_nan() || (0.0..=3.2).contains(&self.frame.age)
    }
    fn amplitude(&mut self, amplitude: f64) -> bool {
        self.frame.amp = amplitude;
        amplitude > 0.0 || amplitude.is_nan()
    }
    fn measure(&mut self, direction: [f64; 3], width: f64, speed: f64) {
        let f = &mut self.frame;
        let x1 = direction[0] * f.cy - direction[2] * f.sy;
        let z1 = direction[0] * f.sy + direction[2] * f.cy;
        f.view = [
            x1,
            direction[1] * f.ct - z1 * f.st,
            direction[1] * f.st + z1 * f.ct,
        ];
        let to_front = clamp(f.view[2], -1.0, 1.0).acos();
        let half = width * 0.8;
        let dist = (speed * f.age - to_front).abs();
        f.crest = if dist < half {
            0.5 * (1.0 + (dist / half * PI).cos())
        } else {
            0.0
        };
    }
    fn release(&mut self, release: f64) -> bool {
        self.frame.held = self.frame.time < release;
        !self.frame.held
    }
    fn energy(&mut self, release: f64) {
        let f = &mut self.frame;
        let held = if f.held {
            1.0
        } else {
            maximum(0.0, 1.0 - (f.time - release) / 1.5)
        };
        f.energy = f.amp * (0.65 * (-f.age * 1.6).exp() + 0.55 * f.crest + 0.18 * held);
        self.energy[f.index] = f.energy as f32;
        f.total += f.energy;
    }
    fn color(&mut self, color: [f64; 3], wave_amp: f64) {
        let f = &mut self.frame;
        for (sum, c) in f.color.iter_mut().zip(color) {
            *sum += c * f.energy;
        }
        let lift = f.amp * f.crest * wave_amp * 12.0;
        let raw_len = f.view[0].hypot(f.view[1]);
        let len = if raw_len == 0.0 || raw_len.is_nan() {
            1.0
        } else {
            raw_len
        };
        f.nod_drive += lift * (0.5 - f.view[1] / len * 0.5);
        f.turn_drive += lift * (f.view[0] / len);
    }
    fn rank(&mut self) {
        for k in 0..LIGHT_COUNT {
            let mut best = -1;
            let mut bv = 0.002;
            for i in 0..VOICE_COUNT {
                let energy = f64::from(self.energy[i]);
                if energy <= bv {
                    continue;
                }
                if !self.selected[..k].contains(&(i as i32)) {
                    best = i as i32;
                    bv = energy;
                }
            }
            self.selected[k] = best;
        }
        self.frame.cap = if self.frame.total > 0.75 {
            0.75 / self.frame.total
        } else {
            1.0
        };
    }
    fn light_color(&mut self, slot: usize, color: [f64; 3]) {
        let index = self.selected[slot];
        self.uniforms.light_colors[slot] = if index < 0 {
            [0.0; 3]
        } else {
            let energy = f64::from(self.energy[index as usize]) * self.frame.cap;
            color.map(|c| c * energy)
        };
    }
    fn finish(&mut self) {
        let f = &self.frame;
        let pulse = minimum(f.total, 0.75);
        self.uniforms.pulse = if f.total > 0.0 {
            let n = pulse / f.total;
            f.color.map(|c| c * n)
        } else {
            [0.0; 3]
        };
        let h = clamp(f.dt, 0.0, 0.05);
        self.motion.nod = self.nod.step(f.nod_drive.tanh(), h, 24.0);
        self.motion.turn = self.turn.step(f.turn_drive.tanh(), h, 18.0);
        self.motion.pulse = pulse;
    }
    /// Color is called in input order for eligible voices, then in descending
    /// f32-energy order for selected lights. The host owns the live theme.
    pub fn step(
        &mut self,
        time: f64,
        dt: f64,
        yaw: f64,
        tilt: f64,
        voices: &[Voice; VOICE_COUNT],
        mut color_of: impl FnMut(usize) -> [f64; 3],
    ) {
        self.begin(time, dt, yaw, tilt);
        for (index, voice) in voices.iter().enumerate() {
            if !self.onset(index, voice.onset) || !self.amplitude(voice.amplitude) {
                continue;
            }
            self.measure(voice.direction, voice.wave_width, voice.wave_speed);
            let reread = self.release(voice.release);
            self.energy(if reread { voice.release } else { 0.0 });
            let color = color_of(index);
            self.color(color, voice.wave_amplitude);
        }
        self.rank();
        for slot in 0..LIGHT_COUNT {
            let index = self.selected[slot];
            if index < 0 {
                self.light_color(slot, [0.0; 3]);
                continue;
            }
            self.light_color(slot, color_of(index as usize));
            self.uniforms.light_directions[slot] = voices[index as usize].direction;
        }
        self.finish();
    }
    fn packet(&self, out: &mut [f64; PACKET_LEN]) {
        for (i, color) in self.uniforms.bands.iter().enumerate() {
            out[i * 3..i * 3 + 3].copy_from_slice(color);
        }
        let u = &self.uniforms;
        out[24..27].copy_from_slice(&u.pole);
        out[27..30].copy_from_slice(&u.tint);
        out[30..33].copy_from_slice(&u.pulse);
        out[33..38].copy_from_slice(&[u.yaw, u.tilt, u.pattern_from, u.pattern_to, u.morph]);
        for i in 0..LIGHT_COUNT {
            out[38 + i * 3..41 + i * 3].copy_from_slice(&u.light_directions[i]);
            out[50 + i * 3..53 + i * 3].copy_from_slice(&u.light_colors[i]);
            out[65 + i] = f64::from(self.selected[i]);
        }
        out[62..65].copy_from_slice(&[self.motion.nod, self.motion.turn, self.motion.pulse]);
        for (index, energy) in self.energy.iter().enumerate() {
            out[69 + index] = f64::from(*energy);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraFit {
    pub aspect: f64,
    pub fov: f64,
}
pub fn fit_camera(width: f64, height: f64, radius_px: f64, camera_distance: f64) -> CameraFit {
    CameraFit {
        aspect: width / height,
        fov: 2.0 * (height / (2.0 * camera_distance * radius_px)).atan() * 180.0 / PI,
    }
}
struct Instance {
    model: OrbLight,
    packet: [f64; PACKET_LEN],
}
#[derive(Default)]
struct Registry {
    next: u32,
    entries: BTreeMap<u32, Box<Instance>>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        if let Some(id) = self.next.checked_add(1) {
            self.next = id;
            id
        } else {
            0
        }
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
fn change(id: u32, apply: impl FnOnce(&mut OrbLight)) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(entry) = r.entries.get_mut(&id) else {
            return 0;
        };
        apply(&mut entry.model);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_orb_light_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_orb_light_packet_len() -> u32 {
    PACKET_LEN as u32
}
#[no_mangle]
pub extern "C" fn note_orb_light_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        if id != 0 {
            r.entries.insert(
                id,
                Box::new(Instance {
                    model: OrbLight::new(),
                    packet: [0.0; PACKET_LEN],
                }),
            );
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_orb_light_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().entries.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_orb_light_live() -> u32 {
    REGISTRY.with(|r| r.borrow().entries.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_orb_light_packet(id: u32) -> *const f64 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(entry) = r.entries.get_mut(&id) else {
            return std::ptr::null();
        };
        entry.model.packet(&mut entry.packet);
        entry.packet.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn note_orb_light_palette(id: u32, index: u32, r: f64, g: f64, b: f64) -> u32 {
    if index >= 8 {
        return 0;
    }
    change(id, |m| m.uniforms.bands[index as usize] = [r, g, b])
}
#[no_mangle]
pub extern "C" fn note_orb_light_pole(id: u32, r: f64, g: f64, b: f64) -> u32 {
    change(id, |m| m.uniforms.pole = [r, g, b])
}
#[no_mangle]
pub extern "C" fn note_orb_light_tint(id: u32, present: u32, r: f64, g: f64, b: f64) -> u32 {
    change(id, |m| m.set_tint((present != 0).then_some([r, g, b])))
}
#[no_mangle]
pub extern "C" fn note_orb_light_pattern(id: u32, from: f64, to: f64, morph: f64) -> u32 {
    change(id, |m| m.set_pattern(from, to, morph))
}
#[no_mangle]
pub extern "C" fn note_orb_light_begin(id: u32, time: f64, dt: f64, yaw: f64, tilt: f64) -> u32 {
    change(id, |m| m.begin(time, dt, yaw, tilt))
}
#[no_mangle]
pub extern "C" fn note_orb_light_onset(id: u32, index: u32, onset: f64) -> u32 {
    if index >= VOICE_COUNT as u32 {
        return 0;
    }
    let mut yes = false;
    change(id, |m| yes = m.onset(index as usize, onset));
    u32::from(yes)
}
#[no_mangle]
pub extern "C" fn note_orb_light_amplitude(id: u32, amp: f64) -> u32 {
    let mut yes = false;
    change(id, |m| yes = m.amplitude(amp));
    u32::from(yes)
}
#[no_mangle]
pub extern "C" fn note_orb_light_measure(
    id: u32,
    x: f64,
    y: f64,
    z: f64,
    width: f64,
    speed: f64,
) -> u32 {
    change(id, |m| m.measure([x, y, z], width, speed))
}
#[no_mangle]
pub extern "C" fn note_orb_light_release(id: u32, release: f64) -> u32 {
    let mut yes = false;
    change(id, |m| yes = m.release(release));
    u32::from(yes)
}
#[no_mangle]
pub extern "C" fn note_orb_light_energy(id: u32, release: f64) -> u32 {
    change(id, |m| m.energy(release))
}
#[no_mangle]
pub extern "C" fn note_orb_light_color(id: u32, r: f64, g: f64, b: f64, wave_amp: f64) -> u32 {
    change(id, |m| m.color([r, g, b], wave_amp))
}
#[no_mangle]
pub extern "C" fn note_orb_light_rank(id: u32) -> u32 {
    change(id, |m| m.rank())
}
#[no_mangle]
pub extern "C" fn note_orb_light_selected(id: u32, index: u32) -> i32 {
    REGISTRY.with(|r| {
        r.borrow()
            .entries
            .get(&id)
            .and_then(|m| m.model.selected.get(index as usize))
            .copied()
            .unwrap_or(-1)
    })
}
#[no_mangle]
pub extern "C" fn note_orb_light_light_color(id: u32, index: u32, r: f64, g: f64, b: f64) -> u32 {
    if index >= LIGHT_COUNT as u32 {
        return 0;
    }
    change(id, |m| m.light_color(index as usize, [r, g, b]))
}
#[no_mangle]
pub extern "C" fn note_orb_light_direction(id: u32, index: u32, x: f64, y: f64, z: f64) -> u32 {
    if index >= LIGHT_COUNT as u32 {
        return 0;
    }
    change(id, |m| {
        m.uniforms.light_directions[index as usize] = [x, y, z]
    })
}
#[no_mangle]
pub extern "C" fn note_orb_light_finish(id: u32) -> u32 {
    change(id, |m| m.finish())
}
#[no_mangle]
pub extern "C" fn note_orb_light_camera(
    width: f64,
    height: f64,
    radius: f64,
    distance: f64,
    field: u32,
) -> f64 {
    let fit = fit_camera(width, height, radius, distance);
    if field == 0 {
        fit.aspect
    } else {
        fit.fov
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn voices() -> [Voice; VOICE_COUNT] {
        [Voice::default(); VOICE_COUNT]
    }
    #[test]
    fn palette_tint_patterns_and_camera_are_shared() {
        let mut light = OrbLight::new();
        let colors = std::array::from_fn(|i| [i as f64, 0.5, 0.2]);
        light.set_palette(colors, None);
        assert_eq!(light.uniforms().pole, colors[0]);
        light.set_tint(Some([0.1, 0.2, 0.3]));
        light.set_tint(None);
        assert_eq!(light.uniforms().tint, [0.1, 0.2, 0.3]);
        light.set_pattern(1.0, 2.0, 0.5);
        assert_eq!(light.uniforms().morph, 0.5);
        light.set_pattern(1.0, 1.0, f64::NAN);
        assert_eq!(light.uniforms().morph, 0.0);
        assert_eq!(
            fit_camera(400.0, 200.0, 100.0, 1.0),
            CameraFit {
                aspect: 2.0,
                fov: 90.0
            }
        );
    }
    #[test]
    fn equal_float32_energy_ranks_in_input_order_and_keeps_four() {
        let mut light = OrbLight::new();
        let mut voices = voices();
        for v in &mut voices {
            v.onset = 0.0;
            v.release = 10.0;
            v.amplitude = 0.5;
            v.direction = [0.0, 0.0, 1.0];
        }
        let mut calls = Vec::new();
        light.step(0.0, 0.01, 0.0, 0.0, &voices, |i| {
            calls.push(i);
            [1.0; 3]
        });
        assert_eq!(light.selected(), &[0, 1, 2, 3]);
        assert_eq!(&calls[..16], &(0..16).collect::<Vec<_>>());
        assert_eq!(&calls[16..], &[0, 1, 2, 3]);
        assert_eq!(light.motion().pulse, 0.75);
        assert_eq!(light.energies()[0], (0.5_f64 * (0.65 + 0.55 + 0.18)) as f32);
    }
    #[test]
    fn empty_lights_zero_color_but_retain_last_directions() {
        let mut light = OrbLight::new();
        let mut voices = voices();
        voices[2].onset = 0.0;
        voices[2].release = 1.0;
        voices[2].amplitude = 0.8;
        voices[2].direction = [1.0, 0.0, 0.0];
        light.step(0.0, 0.016, 0.0, 0.0, &voices, |_| [0.2, 0.5, 1.0]);
        assert_eq!(light.uniforms().light_directions[0], [1.0, 0.0, 0.0]);
        light.step(4.0, 0.016, 0.0, 0.0, &voices, |_| panic!("expired voice"));
        assert_eq!(light.selected(), &[-1; 4]);
        assert_eq!(light.uniforms().light_colors, [[0.0; 3]; 4]);
        assert_eq!(light.uniforms().light_directions[0], [1.0, 0.0, 0.0]);
        assert_eq!(light.motion().pulse, 0.0);
    }
    #[test]
    fn native_step_consumes_existing_voice_bank_and_clamps_frame_time() {
        use crate::constellation_voices::{Pose, VoiceBank};
        let mut bank = VoiceBank::new();
        bank.note_on(
            60.0,
            0.7,
            Pose {
                time: 0.0,
                yaw: 0.0,
                shell_spin: [0.0; 3],
            },
        );
        let mut a = OrbLight::new();
        let mut b = OrbLight::new();
        a.step(0.8, 0.05, 0.0, 0.0, bank.voices(), |_| [1.0; 3]);
        b.step(0.8, 5.0, 0.0, 0.0, bank.voices(), |_| [1.0; 3]);
        assert_eq!(a.motion(), b.motion());
        assert!(a.motion().pulse > 0.0);
    }
    #[test]
    fn handles_never_recycle_on_exhaustion() {
        let mut r = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(r.id(), u32::MAX);
        assert_eq!(r.id(), 0);
        assert_eq!(r.id(), 0);
    }
}
