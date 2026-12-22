//! A saved project has to come back with the same sound: every instrument a
//! host could already choose renders one phrase to the same samples.
//! The constants are macOS on Apple silicon (other maths libraries round
//! differently).
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use note_plugin::*;

fn phrase(player: *mut Player, instrument: u32) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let (mut l, mut r) = ([0.0_f32; 480], [0.0_f32; 480]);
    unsafe {
        note_instrument(player, instrument);
        for block in 0..150 {
            match block {
                1 => note_event(player, 0x90, 48, 104),
                2 => note_event(player, 0x90, 64, 72),
                10 => note_event(player, 0xb0, 64, 127),
                20 => note_controls(player, 0.8, 0.2, 0.7, 0.6, 0.9, 0.0),
                30 => note_event(player, 0x90, 67, 40),
                45 => note_event(player, 0xe0, 0, 96),
                60 => note_event(player, 0x80, 48, 0),
                70 => note_event(player, 0x90, 72, 127),
                90 => note_event(player, 0xb0, 64, 0),
                100 => note_event(player, 0xb0, 123, 0),
                _ => (),
            }
            note_render(player, l.as_mut_ptr(), r.as_mut_ptr(), 480);
            for x in l.iter().chain(&r) {
                for byte in x.to_bits().to_le_bytes() {
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
    }
    hash
}

#[test]
fn the_first_twelve_instruments_sound_bit_for_bit_as_before() {
    let hashes: Vec<u64> = (0..12)
        .map(|instrument| {
            let player = note_create(48_000.0);
            assert!(!player.is_null());
            let hash = phrase(player, instrument);
            unsafe { note_destroy(player) };
            hash
        })
        .collect();
    assert_eq!(hashes, BEFORE, "{hashes:#018x?}");
}

const BEFORE: [u64; 12] = [
    0x5e54_0557_af77_f475,
    0x18a0_8fb4_5593_e5c0,
    0x81c6_1c23_e919_937d,
    0xcbd2_8408_f217_bf0b,
    0x0a89_b8a7_e926_bc4a,
    0xa3d7_d216_e547_fd95,
    0xda46_559d_1e3e_9a4e,
    0x4987_e643_4172_684a,
    0xbc8e_fcde_738b_bcb2,
    0x69a7_1db4_ed58_2c7f,
    0x53f2_364a_7434_5b0d,
    0xbabd_57c7_f418_ba95,
];
