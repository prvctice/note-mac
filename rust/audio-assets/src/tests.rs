use super::*;

const RECORDING: &[u8] = include_bytes!("../tests/fixtures/stereo24-4097.flac");

#[test]
fn integer_fixtures_decode_exactly_at_native_rate_and_keep_channel_order() {
    for (bytes, bits, channels, frames) in [
        (
            include_bytes!("../tests/fixtures/mono16-1025.flac").as_slice(),
            16,
            1,
            1025,
        ),
        (
            include_bytes!("../tests/fixtures/stereo24-4097.flac").as_slice(),
            24,
            2,
            4097,
        ),
    ] {
        let pcm = decode_flac(bytes, 48000.0).unwrap();
        assert_eq!(pcm.info().frames, frames);
        assert_eq!(pcm.info().channels, channels);
        for i in 0..frames {
            for c in 0..channels {
                let integer = if bits == 16 {
                    (i * 271 + 1234) % 65536
                } else if c == 0 {
                    (i * 194279 + 16909060) % 16777216
                } else {
                    (i * 739391 + 43981) % 16777216
                };
                let signed = integer as i32 - (1 << (bits - 1));
                let scale = if bits == 16 && signed >= 0 {
                    1.0_f32 / 32767.0
                } else {
                    2.0_f32.powi(1 - bits)
                };
                assert_eq!(pcm.channel(c).unwrap()[i], signed as f32 * scale);
            }
        }
    }
}
fn metadata(mut bytes: Vec<u8>, channels: u64, bits: u64, frames: u64) -> Vec<u8> {
    let packed = (48000_u64 << 44) | ((channels - 1) << 41) | ((bits - 1) << 36) | frames;
    bytes[18..26].copy_from_slice(&packed.to_be_bytes());
    bytes
}
#[test]
fn rejects_invalid_rates_before_decoding_or_allocating_pcm() {
    for rate in [0.0, 7999.0, 384001.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            decode_flac(RECORDING, rate),
            Err(Error::SampleRate)
        ));
    }
}
#[test]
fn metadata_bounds_and_geometry_are_checked_before_decode() {
    assert!(matches!(decode_flac(&[], 48000.0), Err(Error::EncodedSize)));
    let mut bad = RECORDING.to_vec();
    bad[5..8].copy_from_slice(&[255; 3]);
    assert!(matches!(decode_flac(&bad, 48000.0), Err(Error::Metadata)));
    for (channels, bits, frames) in [(3, 24, 100), (2, 32, 100), (2, 24, 0), (2, 24, 8_000_001)] {
        let bad = metadata(RECORDING.to_vec(), channels, bits, frames);
        assert!(decode_flac(&bad, 48000.0).is_err());
    }
    let large = metadata(RECORDING.to_vec(), 2, 24, 8_000_000);
    assert!(matches!(
        decode_flac(&large, 384000.0),
        Err(Error::Capacity)
    ));
}
#[test]
fn truncated_corrupt_and_misdeclared_recordings_never_return_partial_pcm() {
    assert!(decode_flac(&RECORDING[..RECORDING.len() - 1], 48000.0).is_err());
    let mut corrupt = RECORDING.to_vec();
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(decode_flac(&corrupt, 48000.0).is_err());
    for frames in [1, 7_999_999] {
        let bad = metadata(RECORDING.to_vec(), 2, 24, frames);
        assert!(decode_flac(&bad, 48000.0).is_err());
    }
}
#[test]
fn native_rate_preserves_stereo_without_scaling_or_mixing() {
    let pcm = decode_flac(RECORDING, 48000.0).unwrap();
    let packed = u64::from_be_bytes(RECORDING[18..26].try_into().unwrap());
    assert_eq!(pcm.info().frames as u64, packed & ((1_u64 << 36) - 1));
    assert_eq!(pcm.info().channels, 2);
    assert_eq!(pcm.info().rate, 48000.0);
    let left = pcm.channel(0).unwrap();
    let right = pcm.channel(1).unwrap();
    assert!(left.iter().zip(right).any(|(l, r)| (l - r).abs() > 0.01));
    assert!(left
        .iter()
        .chain(right)
        .all(|v| v.is_finite() && v.abs() < 1.0));
}
#[test]
fn preparation_abi_retries_bad_input_and_retains_immutable_decoded_pcm() {
    unsafe {
        use crate::wasm::*;
        assert!(note_asset_new(0).is_null());
        assert!(note_asset_new(MAX_ENCODED_BYTES + 1).is_null());
        let host = note_asset_new(RECORDING.len());
        assert_eq!(note_asset_frames(host), 0);
        assert_eq!(note_asset_channels(host), 0);
        assert!(note_asset_channel(host, 0).is_null());
        assert_ne!(note_asset_decode(host, 48000.0), 0);
        std::slice::from_raw_parts_mut(note_asset_input(host), RECORDING.len())
            .copy_from_slice(RECORDING);
        assert_eq!(note_asset_decode(host, f64::NAN), 5);
        assert_eq!(note_asset_decode(host, 48000.0), 0);
        assert_eq!(note_asset_channels(host), 2);
        let left = std::slice::from_raw_parts(note_asset_channel(host, 0), note_asset_frames(host));
        let before = left[1000];
        std::slice::from_raw_parts_mut(note_asset_input(host), RECORDING.len()).fill(255);
        assert_eq!(left[1000], before);
        assert_eq!(note_asset_decode(host, 44100.0), 8);
        assert!(note_asset_channel(host, 2).is_null());
        note_asset_free(host);
    }
}
