//! How more than two channels fold to stereo: each speaker goes to its own
//! side, the centre to both, the sides and rears 3 dB down, and the
//! low-frequency channel is left out.

#[derive(Clone, Copy)]
enum Speaker {
    Left,
    Right,
    Centre,
    Low,
    LeftSide,
    RightSide,
    Back,
}
use Speaker::*;

const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn weight(speaker: Speaker) -> [f32; 2] {
    match speaker {
        Left => [1.0, 0.0],
        Right => [0.0, 1.0],
        Centre => [HALF_POWER, HALF_POWER],
        Low => [0.0, 0.0],
        LeftSide => [HALF_POWER, 0.0],
        RightSide => [0.0, HALF_POWER],
        Back => [0.5, 0.5],
    }
}

/// `AudioChannelLabel`.
fn label(label: u32) -> Option<Speaker> {
    Some(match label {
        1 | 7 => Left,
        2 | 8 => Right,
        3 => Centre,
        4 => Low,
        5 | 10 | 33 => LeftSide,
        6 | 11 | 34 => RightSide,
        9 => Back,
        _ => return None,
    })
}

/// The named `AudioChannelLayoutTag`s of files people have.
fn tagged(tag: u32) -> Option<&'static [Speaker]> {
    const L: Speaker = Left;
    const R: Speaker = Right;
    const C: Speaker = Centre;
    const X: Speaker = Low;
    const LS: Speaker = LeftSide;
    const RS: Speaker = RightSide;
    Some(match tag >> 16 {
        108 => &[L, R, LS, RS],
        113 => &[L, R, C],
        114 => &[C, L, R],
        115 => &[L, R, C, Back],
        116 => &[C, L, R, Back],
        117 => &[L, R, C, LS, RS],
        118 => &[L, R, LS, RS, C],
        119 => &[L, C, R, LS, RS],
        120 => &[C, L, R, LS, RS],
        121 => &[L, R, C, X, LS, RS],
        122 => &[L, R, LS, RS, C, X],
        123 => &[L, C, R, LS, RS, X],
        124 => &[C, L, R, LS, RS, X],
        125 => &[L, R, C, X, LS, RS, Back],
        126 => &[L, R, C, X, LS, RS, L, R],
        127 => &[C, L, R, L, R, LS, RS, X],
        128 => &[L, R, C, X, LS, RS, LS, RS],
        141 => &[C, L, R, LS, RS, Back],
        142 => &[C, L, R, LS, RS, Back, X],
        143 => &[C, L, R, LS, RS, LS, RS],
        _ => return None,
    })
}

/// A WAVE channel mask (`AudioChannelBitmap`), in its bit order.
fn mapped(bitmap: u32) -> Vec<Speaker> {
    const ORDER: [Speaker; 11] = [
        Left, Right, Centre, Low, LeftSide, RightSide, Left, Right, Back, LeftSide, RightSide,
    ];
    ORDER
        .iter()
        .enumerate()
        .filter(|(bit, _)| bitmap & (1 << bit) != 0)
        .map(|(_, &s)| s)
        .collect()
}

/// The WAVE order a file without a layout is taken to be in.
fn assumed(channels: usize) -> Vec<Speaker> {
    match channels {
        3 => vec![Left, Right, Centre],
        4 => vec![Left, Right, LeftSide, RightSide],
        5 => vec![Left, Right, Centre, LeftSide, RightSide],
        6 => vec![Left, Right, Centre, Low, LeftSide, RightSide],
        8 => vec![
            Left, Right, Centre, Low, LeftSide, RightSide, LeftSide, RightSide,
        ],
        n => (0..n)
            .map(|i| if i % 2 == 0 { Left } else { Right })
            .collect(),
    }
}

/// Left and right weights for each of `channels`, from the words of an
/// `AudioChannelLayout` (tag, bitmap, count, then 5 words a description).
pub(super) fn fold(words: &[u32], channels: usize) -> Vec<[f32; 2]> {
    let speakers = match words {
        [0, _, count, rest @ ..] if *count as usize == channels && rest.len() >= channels * 5 => {
            rest.chunks_exact(5).map(|d| label(d[0])).collect()
        }
        [tag, bitmap, ..] if *tag == 1 << 16 => Some(mapped(*bitmap)),
        [tag, ..] => tagged(*tag).map(<[Speaker]>::to_vec),
        [] => None,
    };
    speakers
        .filter(|s| s.len() == channels)
        .unwrap_or_else(|| assumed(channels))
        .into_iter()
        .map(weight)
        .collect()
}
