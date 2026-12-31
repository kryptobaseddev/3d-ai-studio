//! Sound files (WAV).

use crate::Said;
use std::{fs::File, io::Read};

fn broken(why: &str) -> String {
    format!("that WAV file could not be read ({why}); save it again as a normal 16-bit WAV")
}

/// The sound as one line, at most ten minutes of it.
fn read(path: &str) -> Said<Vec<f64>> {
    let mut file = File::open(path).map_err(|e| broken(&e.to_string()))?;
    let mut next = |n: usize| -> Said<Vec<u8>> {
        let mut b = vec![];
        (&mut file)
            .take(n as u64)
            .read_to_end(&mut b)
            .map_err(|e| broken(&e.to_string()))?;
        Ok(b)
    };
    let two = |b: &[u8], i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
    let four = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
    let top = next(12)?;
    if top.len() < 12 || &top[..4] != b"RIFF" || &top[8..] != b"WAVE" {
        return Err(broken("it is not a WAV file"));
    }
    let mut kind = None; // channels, bytes in a sample, bytes in ten minutes
    loop {
        let head = next(8)?;
        if head.len() < 8 {
            return Err(broken("it has no sound in it"));
        }
        let long = four(&head, 4);
        match (&head[..4], kind) {
            (b"fmt ", _) => {
                let f = next(long.min(4096))?;
                if f.len() < 16 || !matches!(two(&f, 0), 1 | 0xfffe) {
                    return Err(broken("it is packed"));
                }
                let (channels, wide) = (two(&f, 2), two(&f, 14).div_ceil(8));
                if channels == 0 || !(1..=4).contains(&wide) {
                    return Err(broken("it has an unknown form"));
                }
                kind = Some((channels, wide, four(&f, 4).saturating_mul(600 * channels * wide)));
            }
            (b"data", Some((channels, wide, most))) => {
                let raw = next(long.min(most))?;
                let one = |b: &[u8]| match *b {
                    [a] => f64::from(a) - 128.0,
                    [a, b] => i16::from_le_bytes([a, b]).into(),
                    [a, b, c] => (i32::from_le_bytes([0, a, b, c]) >> 8).into(),
                    [a, b, c, d] => i32::from_le_bytes([a, b, c, d]).into(),
                    _ => 0.0,
                };
                let all: Vec<f64> = raw.chunks_exact(wide).map(one).collect();
                return Ok(all
                    .chunks_exact(channels)
                    .map(|c| c.iter().sum::<f64>() / channels as f64)
                    .collect());
            }
            _ => {
                next(long + long % 2)?;
            }
        }
    }
}

/// How loud each of `n` equal parts is, up to 1, with the quiet ones lifted a little.
pub fn loudness(path: &str, n: usize) -> Said<Vec<f64>> {
    let all = read(path)?;
    if all.len() < 200 {
        return Err("that sound is too short".into());
    }
    let (long, more) = (all.len() / n, all.len() % n);
    let mut rest = &all[..];
    let mut out = vec![];
    for i in 0..n {
        let (part, after) = rest.split_at(long + usize::from(i < more));
        out.push((part.iter().map(|v| v * v).sum::<f64>() / part.len() as f64).sqrt());
        rest = after;
    }
    let top = out.iter().copied().fold(0.0, f64::max);
    if top <= 0.0 {
        return Err("that sound is silent".into());
    }
    Ok(out.iter().map(|v| (v / top).powf(0.7)).collect())
}
