//! Pitch detection (YIN) on the unprocessed guitar signal.
use serde::Serialize;
pub const WIN: usize = 4096;
#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct Pitch { pub hz: f32, pub note: String, pub octave: i32, pub cents: f32 }

pub fn detect(x: &[f32], sr: f32) -> Option<Pitch> {
    let n = x.len(); let half = n / 2; let rms = (x.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt(); if rms < 0.0012 { return None }
    let max = ((sr / 27.0) as usize).min(half - 2); let min = (sr / 1400.0) as usize; let w = n - max;
    let mut d = vec![0f32; max + 1]; for t in 1..=max { d[t] = x[..w].iter().zip(&x[t..t + w]).map(|(a, b)| (a - b) * (a - b)).sum() }
    let mut c = vec![1f32; max + 1]; let mut s = 0.0; for t in 1..=max { s += d[t]; c[t] = if s > 0.0 { d[t] * t as f32 / s } else { 1.0 } }
    let mut t = min; let t = loop { if t >= max { return None } if c[t] < 0.14 { while t + 1 < max && c[t + 1] < c[t] { t += 1 } break t } t += 1 };
    let (a, b, e) = (d[t - 1], d[t], d[t + 1]); let den = a - 2.0 * b + e; let off = if den.abs() > 1e-12 { (0.5 * (a - e) / den).clamp(-0.5, 0.5) } else { 0.0 };
    let hz = sr / (t as f32 + off); let m = 69.0 + 12.0 * (hz / 440.0).log2(); let r = m.round(); let i = r as i32;
    Some(Pitch { hz, note: ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"][i.rem_euclid(12) as usize].into(), octave: i.div_euclid(12) - 1, cents: (m - r) * 100.0 })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn guitar_and_bass_strings_within_two_cents() {
        for sr in [44100.0f32, 48000.0] { for (hz, n, o) in [(41.203f32, "E", 1), (55.0, "A", 1), (82.407, "E", 2), (110.0, "A", 2), (146.83, "D", 3), (196.0, "G", 3), (246.94, "B", 3), (329.63, "E", 4), (659.26, "E", 5)] {
            let x: Vec<f32> = (0..WIN).map(|i| { let p = 2.0 * std::f64::consts::PI * hz as f64 * i as f64 / sr as f64; (0.05 * p.sin() + 0.06 * (2.0 * p).sin() + 0.03 * (3.0 * p).sin()) as f32 }).collect();
            let p = detect(&x, sr).unwrap(); assert_eq!((p.note.as_str(), p.octave), (n, o)); assert!(p.cents.abs() < 2.0, "{hz}: {}", p.cents);
        } }
    }
    #[test] fn silence_and_noise_give_nothing() { assert!(detect(&[0.0; WIN], 48000.0).is_none()); let mut s = 1u32; let x: Vec<f32> = (0..WIN).map(|_| { s = s.wrapping_mul(1664525).wrapping_add(1013904223); (s >> 16) as f32 / 65536.0 - 0.5 }).collect(); assert!(detect(&x, 48000.0).is_none()) }
}
