//! Turns a Riffline sound into the amp sim's own settings, so it can live in one of the amp sim's slots.
//! The amp sim has six blocks: dynamics/drive, amp, modulation, delay, reverb and cabinet. Each has an on/off flag,
//! a type and up to six knobs from 0 to 100. The models differ from Riffline's, so the result is close, not identical.
use crate::amp::{Raw, SIZE};
use crate::settings::Chain;

const FX: usize = 0; const AMP: usize = 1; const MOD: usize = 2; const DLY: usize = 3; const REV: usize = 4; const CAB: usize = 5;
/// Nearest amp and cabinet on the amp sim for each of Riffline's.
const AMPS: [u8; 8] = [5, 4, 14, 2, 9, 0, 18, 13];
const CABS: [u8; 5] = [0, 1, 3, 6, 18];
/// Cabinet that suits each Riffline amp, used when a loaded cabinet file can't be sent.
const MATCH: [u8; 8] = [0, 0, 1, 2, 2, 3, 4, 1];

struct Out(Raw);
impl Out {
    fn on(&self, m: usize) -> bool { self.0[8 + m] == 1 }
    fn power(&mut self, m: usize, on: bool) { self.0[8 + m] = on as u8 }
    fn get(&self, m: usize, k: usize) -> f32 { let i = 20 + 12 * m + 2 * k; u16::from_le_bytes([self.0[i], self.0[i + 1]]) as f32 }
    fn set(&mut self, m: usize, k: usize, v: f32) { let i = 20 + 12 * m + 2 * k; self.0[i..i + 2].copy_from_slice(&(v.round().clamp(0.0, 100.0) as u16).to_le_bytes()) }
    fn block(&mut self, m: usize, kind: u8, knobs: &[f32]) { self.power(m, true); self.0[14 + m] = kind; for k in 0..6 { self.set(m, k, knobs.get(k).copied().unwrap_or(0.0)) } }
}

/// `base` is what the amp sim is playing now. Anything Riffline's sound doesn't decide is kept from it.
pub fn to_amp(c: &Chain, base: &Raw) -> Raw {
    let mut o = Out(*base); if c.mode == 0 { return o.0 }
    let full = c.mode == 2;
    if full { let mut r = [0u8; SIZE]; r[..2].copy_from_slice(&base[..2]); for i in 0..6 { r[2 + i] = i as u8 } o = Out(r);
        // Sensible resting values for blocks that end up switched off.
        o.block(MOD, 0, &[30.0, 50.0, 50.0]); o.block(DLY, 0, &[38.0, 20.0, 12.0]); o.block(REV, 0, &[40.0, 13.0, 80.0, 80.0, 40.0]); for m in [MOD, DLY, REV] { o.power(m, false) } }
    // Amounts follow the maker's own 80 presets: boost never goes below 50 (it cuts the signal there), and its mixes sit well under Riffline's.
    // One block does the work of Riffline's gate, compressor and drive, so the strongest effect wins and the gate rides along with it.
    let gate = if c.gate_on { (c.gate + 90.0) / 0.7 } else { 0.0 };
    let push = [(c.drive_on, c.drive, c.drive_level), (c.od_on, c.od, c.od_level), (c.fz_on, c.fz + 3.0, c.fz_level), (c.hg_on, c.hg, c.hg_level), (c.mc_on, c.mc + 1.0, c.mc_level)].into_iter().filter(|p| p.0).map(|p| 50.0 + p.1 * 5.0 + (p.2 - 5.0) * 2.0).reduce(f32::max);
    if let (true, Some(p)) = (full, push) { o.block(FX, 1, &[gate, p]) }
    else if c.comp_on { o.block(FX, 2, &[gate, c.comp * 10.0, 75.0, 40.0]) }
    else if c.gate_on { if o.on(FX) { o.set(FX, 0, gate) } else { o.block(FX, 0, &[gate]) } }
    let e = if c.eq_on { c.eq } else { [0.0; 5] }; let eq = [(e[0] + e[1]) * 1.25, e[2] * 2.5, (e[3] + e[4]) * 1.25];
    if full {
        let a = (c.amp as usize).min(7);
        // It has no distortion pedals, so the heavy ones are stood in for by its high-gain amps, and fuzz by extra gain.
        let kind = if c.mc_on { 0 } else if c.hg_on && a != 5 { 9 } else { AMPS[a] }; let gain = c.gain * 10.0 + c.trim * 1.5; let gain = if c.mc_on { gain.max(35.0 + c.mc * 5.0) } else if c.hg_on { gain.max(30.0 + c.hg * 5.0) } else if c.fz_on { gain + 10.0 + c.fz * 3.0 } else { gain };
        o.block(AMP, kind, &[gain, c.master * 10.0, c.bass * 10.0 + eq[0], c.mid * 10.0 + eq[1], c.treble * 10.0 + (c.presence - 5.0) * 3.0 + eq[2]]);
        let cab = if c.cab == 6 { MATCH[a] } else { c.cab }; o.block(CAB, CABS[(cab as usize).min(4)], &[100.0, 20.0, 100.0]); o.power(CAB, c.cab_on && cab < 5);
    } else if o.on(AMP) { for k in 0..3 { let v = o.get(AMP, 2 + k); o.set(AMP, 2 + k, v + eq[k]) } }
    // Riffline's speed is in cycles a second, spread so that everyday slow speeds get most of the knob.
    if c.chorus_on { o.block(MOD, 0, &[(c.chorus_rate / 6.0).max(0.0).sqrt() * 100.0, c.chorus_depth * 10.0, c.chorus_mix * 0.55]) }
    else if c.tr_on { o.block(MOD, 2, &[((c.tr_rate - 0.5) / 11.5).max(0.0).sqrt() * 100.0, c.tr_depth * 10.0, 60.0, 50.0]) }
    if c.delay_on { o.block(DLY, 0, &[c.delay_ms / 10.0, c.delay_fb, c.delay_mix * 0.6]) }
    if c.reverb_on { o.block(REV, if c.reverb_size < 4.0 { 0 } else { 1 }, &[c.reverb_size * 10.0, c.reverb_mix * 0.6, 80.0, 80.0, 40.0]) }
    o.0
}

#[cfg(test)]
mod tests {
    use super::*; use crate::{amp::valid, settings::factory};
    fn base() -> Raw { let mut b = [0u8; SIZE]; b[0] = 88; for i in 0..6 { b[2 + i] = i as u8 } b[8] = 1; b[9] = 1; b[13] = 1; b[14] = 1; b[15] = 7; b[19] = 9; b[20] = 10; b[22] = 40; for k in 0..5 { b[32 + 2 * k] = 50 } b[80] = 90; b }
    fn check(r: &Raw) { assert!(valid(r).is_some()); for m in 0..6 { let n = [3, 20, 7, 5, 6, 20][m]; assert!(r[14 + m] < n, "type {} in block {m}", r[14 + m]) } for i in (20..SIZE).step_by(2) { assert!(r[i] <= 100 && r[i + 1] == 0) } }
    #[test] fn every_built_in_sound_is_valid() { for p in factory() { check(&to_amp(&p.chain, &base())) } }
    #[test] fn extremes_stay_in_range() { for s in [0.0f32, 1.0] { for mode in 0..3 { for amp in 0..8 { for cab in 0..7 {
        let t = |lo: f32, hi: f32| lo + (hi - lo) * s; let c = Chain { mode, amp, cab, trim: t(-12.0, 24.0), gate_on: true, gate: t(-90.0, -20.0), comp_on: amp % 2 == 0, comp: t(0.0, 10.0), drive_on: cab % 2 == 0, drive: t(0.0, 10.0), fz_on: amp == 1, hg_on: amp == 2, mc_on: amp == 3, od_on: amp == 4, tr_on: true, chorus_on: amp > 4, fz: t(0.0, 10.0), mc: t(0.0, 10.0), hg: t(0.0, 10.0), tr_rate: t(0.5, 12.0), gain: t(0.0, 10.0), bass: t(0.0, 10.0), mid: t(0.0, 10.0), treble: t(0.0, 10.0), presence: t(0.0, 10.0), master: t(0.0, 10.0), eq_on: true, eq: [t(-12.0, 12.0); 5], chorus_rate: t(0.1, 6.0), chorus_mix: t(0.0, 100.0), delay_on: true, delay_ms: t(40.0, 1200.0), delay_fb: t(0.0, 100.0), delay_mix: t(0.0, 100.0), reverb_on: true, reverb_size: t(0.0, 10.0), reverb_mix: t(0.0, 100.0), ..Chain::default() }; check(&to_amp(&c, &base())) } } } } }
    #[test] fn direct_keeps_the_amp_sims_sound() { assert_eq!(to_amp(&Chain::default(), &base()), base()) }
    #[test] fn effects_keep_the_amp_and_cabinet() {
        let c = Chain { mode: 1, reverb_on: true, reverb_size: 6.0, reverb_mix: 25.0, gate_on: true, gate: -55.0, drive_on: true, ..Chain::default() }; let (r, b) = (to_amp(&c, &base()), base());
        assert_eq!(r[0], b[0]); assert_eq!(r[32..44], b[32..44]); assert_eq!(r[80..92], b[80..92]); assert_eq!((r[14], r[20], r[22]), (1, 50, 40), "keeps the boost, sets its gate"); assert_eq!((r[12], r[18], r[68], r[70]), (1, 1, 60, 15)); assert_eq!(r[11], 0);
    }
    #[test] fn extra_pedals_have_a_stand_in() {
        let c = Chain { mode: 2, amp: 0, ..Chain::default() }; assert_eq!(to_amp(&c, &base())[15], 5); assert_eq!(to_amp(&Chain { mc_on: true, ..c }, &base())[15], 0); assert_eq!(to_amp(&Chain { hg_on: true, ..c }, &base())[15], 9);
        let f = to_amp(&Chain { fz_on: true, ..c }, &base()); assert!(f[15] == 5 && f[8] == 1 && f[14] == 1 && f[22] > 90 && f[32] > 60); let t = to_amp(&Chain { mode: 1, tr_on: true, ..Chain::default() }, &base()); assert_eq!((t[10], t[16]), (1, 2));
    }
    #[test] fn full_amp_replaces_everything() {
        let p = factory().into_iter().find(|p| p.name == "Tight metal").unwrap(); let r = to_amp(&p.chain, &base());
        assert_eq!(r[8..14], [1, 1, 0, 0, 1, 1]); assert_eq!((r[14], r[15], r[19]), (1, 0, 6)); assert!(r[22] >= 50, "boost must not cut the signal"); assert_eq!([r[32], r[34], r[36], r[38], r[40]], [60, 50, 55, 40, 60]); assert_eq!(r[0], 88, "keeps the amp sim's level");
        assert_eq!(to_amp(&Chain { cab_on: false, ..p.chain }, &base())[13], 0);
    }
}
