//! Authored instrument metadata and sound-resolution policy shared by both hosts.
//! Sample availability and DSP implementations remain separate capabilities.
use serde::Serialize;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundDefaults {
    pub attack_ms: f64,
    pub release_ms: f64,
    pub brightness: f64,
    pub reverb: f64,
}
pub const SOFT: SoundDefaults = SoundDefaults {
    attack_ms: 8.0,
    release_ms: 900.0,
    brightness: 6200.0,
    reverb: 0.52,
};
#[derive(Clone, Copy, Debug)]
pub enum ReleaseRule {
    Piano,
    Rhodes,
    Organ,
    Felt,
    Waves,
    Glass,
    Wurlitzer,
    Vibraphone,
    Ice,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub gm: u8,
    pub engine: &'static str,
    pub bus: &'static str,
    pub samples: bool,
    pub sound_defaults: Option<SoundDefaults>,
    pub min_attack_ms: f64,
    pub controls: &'static [&'static str],
    #[serde(skip)]
    pub release: ReleaseRule,
}
pub const FALLBACK: &str = "rhodes";
pub const CATALOG: [Record; 9] = [
    Record {
        id: "piano",
        name: "Grand piano",
        description: "A clear, responsive stereo grand.",
        gm: 0,
        engine: "suite",
        bus: "suite",
        samples: true,
        sound_defaults: None,
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Piano,
    },
    Record {
        id: "rhodes",
        name: "Rhodes",
        description: "Warm tine piano with suitcase motion.",
        gm: 4,
        engine: "rhodes",
        bus: "rhodes",
        samples: false,
        sound_defaults: None,
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Rhodes,
    },
    Record {
        id: "organ",
        name: "Organ",
        description: "Tonewheel registrations, legato percussion, and a rotating cabinet.",
        gm: 16,
        engine: "suite",
        bus: "suite",
        samples: false,
        sound_defaults: None,
        min_attack_ms: 0.0,
        controls: &["registration", "chorus", "rotary"],
        release: ReleaseRule::Organ,
    },
    Record {
        id: "lofi",
        name: "Felt",
        description: "Soft felt piano with a dark tone and a deep room.",
        gm: 0,
        engine: "suite",
        bus: "suite",
        samples: true,
        sound_defaults: Some(SOFT),
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Felt,
    },
    Record {
        id: "waves",
        name: "Waves",
        description: "A slowly opening analog pad.",
        gm: 89,
        engine: "suite",
        bus: "suite",
        samples: false,
        sound_defaults: None,
        min_attack_ms: 120.0,
        controls: &["attack", "release"],
        release: ReleaseRule::Waves,
    },
    Record {
        id: "glass",
        name: "Glass",
        description: "Clear, ringing tones with a gentle decay.",
        gm: 8,
        engine: "suite",
        bus: "suite",
        samples: false,
        sound_defaults: None,
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Glass,
    },
    Record {
        id: "wurlitzer",
        name: "Wurlitzer",
        description:
            "Modeled reed piano. Round at a soft touch, bright and reedy when played hard.",
        gm: 5,
        engine: "suite",
        bus: "suite",
        samples: false,
        sound_defaults: None,
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Wurlitzer,
    },
    Record {
        id: "vibraphone",
        name: "Vibraphone",
        description: "Modeled metal bars with a soft mallet attack and gently pulsing sustain.",
        gm: 11,
        engine: "suite",
        bus: "suite",
        samples: false,
        sound_defaults: None,
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Vibraphone,
    },
    Record {
        id: "ice",
        name: "Ice",
        description: "Soft detuned strings, drifting tape, and a deep room.",
        gm: 49,
        engine: "suite",
        bus: "suite",
        samples: false,
        sound_defaults: Some(SOFT),
        min_attack_ms: 0.0,
        controls: &["release"],
        release: ReleaseRule::Ice,
    },
];
pub fn by_id(id: &str) -> Option<&'static Record> {
    CATALOG.iter().find(|r| r.id == id)
}
pub fn resolve(id: &str) -> &'static Record {
    by_id(id).unwrap_or(&CATALOG[1])
}
fn maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        0.0
    } else {
        a.max(b)
    }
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
impl Record {
    pub fn attack_ms(&self, value: f64) -> f64 {
        maximum(self.min_attack_ms, value)
    }
    pub fn release_seconds(&self, r: f64) -> f64 {
        match self.release {
            ReleaseRule::Piano => 0.12 + r * 0.2,
            ReleaseRule::Rhodes => minimum(r, 1.2) * 0.55 + 0.06,
            ReleaseRule::Organ => 0.035,
            ReleaseRule::Felt => 0.22 + r * 0.2,
            ReleaseRule::Waves => maximum(0.4, r),
            ReleaseRule::Glass => maximum(0.2, r * 0.65),
            ReleaseRule::Wurlitzer => 0.08 + r * 0.22,
            ReleaseRule::Vibraphone => 0.07 + r * 0.28,
            ReleaseRule::Ice => minimum(r, 1.6) * 0.5 + 0.1,
        }
    }
    pub fn release_time(&self, ms: f64) -> f64 {
        self.release_seconds(maximum(0.05, ms / 1000.0))
    }
    pub fn release_from_display(&self, seconds: f64) -> f64 {
        (match self.release {
            ReleaseRule::Piano => (seconds - 0.12) / 0.2,
            ReleaseRule::Rhodes => (minimum(seconds, 0.72) - 0.06) / 0.55,
            ReleaseRule::Organ | ReleaseRule::Waves => seconds,
            ReleaseRule::Felt => (seconds - 0.22) / 0.2,
            ReleaseRule::Glass => seconds / 0.65,
            ReleaseRule::Wurlitzer => (seconds - 0.08) / 0.22,
            ReleaseRule::Vibraphone => (seconds - 0.07) / 0.28,
            ReleaseRule::Ice => (minimum(seconds, 0.9) - 0.1) / 0.5,
        }) * 1000.0
    }
    pub fn selection_policy(&self) -> crate::instrument_selection::VoicePolicy {
        crate::instrument_selection::VoicePolicy {
            id: self.id.into(),
            name: self.name.into(),
            samples: self.samples,
            min_attack_ms: self.min_attack_ms,
            defaults: self
                .sound_defaults
                .map(|s| [s.attack_ms, s.release_ms, s.brightness, s.reverb]),
        }
    }
}
/// Typed native resolution. None means a missing/null per-voice key, not zero/NaN.
pub fn sound(
    record: &Record,
    selected: &str,
    live: [f64; 3],
    stored: Option<[Option<f64>; 3]>,
) -> [f64; 3] {
    let mut value = if record.id == resolve(selected).id {
        live
    } else if let Some(stored) = stored {
        std::array::from_fn(|i| stored[i].unwrap_or(live[i]))
    } else if let Some(s) = record.sound_defaults {
        [s.attack_ms, s.release_ms, s.brightness]
    } else {
        live
    };
    value[0] = record.attack_ms(value[0]);
    value
}

/// Ordered host reads preserve property getters, null fallback and opaque values.
/// This is a stateless continuation: no retained owner, request or browser object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SoundStep {
    Selected,
    UseLive,
    Sounds,
    Stored,
    UseDefaults,
    AttackProbe,
    AttackSecond,
    AttackFallback,
    AttackStored,
    AttackNumber,
    ReleaseProbe,
    ReleaseSecond,
    ReleaseFallback,
    ReleaseStored,
    BrightnessProbe,
    BrightnessSecond,
    BrightnessFallback,
    BrightnessStored,
    OrganRegistration,
    Complete,
}
impl SoundStep {
    fn from_code(code: u32) -> Option<Self> {
        use SoundStep::*;
        [
            Selected,
            UseLive,
            Sounds,
            Stored,
            UseDefaults,
            AttackProbe,
            AttackSecond,
            AttackFallback,
            AttackStored,
            AttackNumber,
            ReleaseProbe,
            ReleaseSecond,
            ReleaseFallback,
            ReleaseStored,
            BrightnessProbe,
            BrightnessSecond,
            BrightnessFallback,
            BrightnessStored,
            OrganRegistration,
            Complete,
        ]
        .get(code as usize)
        .copied()
    }
}
pub fn next_sound(record: &Record, step: SoundStep, reply: u32) -> SoundStep {
    use SoundStep::*;
    // Probe reply 0 = undefined, 1 = null, 2 = other. Presence/identity reads use 0/2.
    let default = if record.sound_defaults.is_some() {
        UseDefaults
    } else {
        UseLive
    };
    match step {
        Selected => {
            if reply == 2 {
                UseLive
            } else {
                Sounds
            }
        }
        Sounds => {
            if reply == 2 {
                Stored
            } else {
                default
            }
        }
        Stored => {
            if reply == 2 {
                AttackProbe
            } else {
                default
            }
        }
        UseLive | UseDefaults => AttackProbe,
        AttackProbe => {
            if reply == 0 {
                AttackFallback
            } else {
                AttackSecond
            }
        }
        AttackSecond => {
            if reply == 1 {
                AttackFallback
            } else {
                AttackStored
            }
        }
        AttackFallback | AttackStored => AttackNumber,
        AttackNumber => ReleaseProbe,
        ReleaseProbe => {
            if reply == 0 {
                ReleaseFallback
            } else {
                ReleaseSecond
            }
        }
        ReleaseSecond => {
            if reply == 1 {
                ReleaseFallback
            } else {
                ReleaseStored
            }
        }
        ReleaseFallback | ReleaseStored => BrightnessProbe,
        BrightnessProbe => {
            if reply == 0 {
                BrightnessFallback
            } else {
                BrightnessSecond
            }
        }
        BrightnessSecond => {
            if reply == 1 {
                BrightnessFallback
            } else {
                BrightnessStored
            }
        }
        BrightnessFallback | BrightnessStored => OrganRegistration,
        OrganRegistration | Complete => Complete,
    }
}
thread_local! {
    static JSON: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}
#[no_mangle]
pub extern "C" fn note_catalog_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_catalog_json() -> usize {
    JSON.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.is_empty() {
            *cache = serde_json::to_vec(&serde_json::json!({"records":CATALOG,"fallback":FALLBACK,
                "defaultGroups":CATALOG.map(|r| u32::from(r.sound_defaults == Some(SOFT))),
                "releaseCoercion":CATALOG.map(|r| match r.release { ReleaseRule::Organ=>0, ReleaseRule::Rhodes|ReleaseRule::Ice|ReleaseRule::Waves=>1, _=>2 }),
                "inverseCoercion":CATALOG.map(|r| if matches!(r.release,ReleaseRule::Rhodes|ReleaseRule::Ice){1}else{2})}))
            .unwrap();
        }
        cache.as_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_catalog_json_len() -> usize {
    JSON.with(|c| c.borrow().len())
}
#[no_mangle]
pub extern "C" fn note_catalog_number(code: u32, operation: u32, value: f64) -> f64 {
    let Some(record) = CATALOG.get(code as usize) else {
        return f64::NAN;
    };
    match operation {
        0 => record.release_seconds(value),
        1 => record.release_from_display(value),
        2 => record.release_time(value),
        3 => record.attack_ms(value),
        _ => f64::NAN,
    }
}
#[no_mangle]
pub extern "C" fn note_catalog_sound_next(code: u32, step: u32, reply: u32) -> u32 {
    match (CATALOG.get(code as usize), SoundStep::from_code(step)) {
        (Some(record), Some(step)) => next_sound(record, step, reply) as u32,
        _ => u32::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_catalog_keeps_order_capabilities_and_fallback() {
        assert_eq!(
            CATALOG.map(|r| r.id),
            [
                "piano",
                "rhodes",
                "organ",
                "lofi",
                "waves",
                "glass",
                "wurlitzer",
                "vibraphone",
                "ice"
            ]
        );
        assert_eq!(resolve("future").id, FALLBACK);
        assert!(by_id("Piano").is_none());
        assert_eq!(
            CATALOG
                .iter()
                .filter(|r| r.samples)
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            ["piano", "lofi"]
        );
        assert_eq!(
            by_id("waves").unwrap().selection_policy().min_attack_ms,
            120.0
        );
    }
    #[test]
    fn native_sound_resolution_keeps_live_stash_defaults_and_missing_keys() {
        let live = [16.0, 700.0, 8500.0];
        assert_eq!(
            sound(resolve("waves"), "waves", live, Some([Some(300.0); 3])),
            [120.0, 700.0, 8500.0]
        );
        assert_eq!(
            sound(
                resolve("waves"),
                "glass",
                live,
                Some([Some(250.0), None, Some(6200.0)])
            ),
            [250.0, 700.0, 6200.0]
        );
        assert_eq!(
            sound(resolve("lofi"), "glass", live, None),
            [8.0, 900.0, 6200.0]
        );
        assert_eq!(sound(resolve("lofi"), "glass", live, Some([None; 3])), live);
        assert!(sound(resolve("waves"), "glass", live, Some([Some(f64::NAN); 3]))[0].is_nan());
    }
    #[test]
    fn release_caps_inverse_and_nonfinite_rules_match_the_voices() {
        assert_eq!(resolve("rhodes").release_time(3000.0), 0.72);
        assert_eq!(resolve("ice").release_from_display(2.0), 1600.0);
        assert_eq!(resolve("waves").release_time(0.0), 0.4);
        assert!(resolve("glass").release_seconds(f64::NAN).is_nan());
        assert_eq!(resolve("organ").release_seconds(f64::NAN), 0.035);
        assert_eq!(resolve("glass").attack_ms(-0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(note_catalog_sound_next(9, 0, 0), u32::MAX);
    }
}
