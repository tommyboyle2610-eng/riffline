//! Real-time signal path. Nothing in `process` allocates, frees or locks.
use crate::resample::{Fr, InputSrc};
use crate::settings::Chain;
use rtrb::{Consumer, Producer};
use std::any::Any;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

#[derive(Default)]
pub struct AF(AtomicU32);
impl AF {
    pub fn get(&self) -> f32 { f32::from_bits(self.0.load(Relaxed)) }
    pub fn set(&self, v: f32) { self.0.store(v.to_bits(), Relaxed) }
    pub fn peak(&self, v: f32) { if v > self.get() { self.set(v) } }
    pub fn take(&self) -> f32 { f32::from_bits(self.0.swap(0, Relaxed)) }
}
/// What the interface shows for one looper layer. `on`: 0 empty, 1 playing, 2 recording.
#[derive(Default)] pub struct LayerPub { pub on: AtomicU32, pub order: AtomicU32, pub vol: AF, pub mute: AtomicBool, pub speed: AF, pub rev: AtomicBool, pub nudge: AF, pub peaks: Peaks }
pub struct Peaks(pub [AF; PEAKS]); impl Default for Peaks { fn default() -> Self { Peaks(std::array::from_fn(|_| AF::default())) } }
/// Numbers the audio thread publishes for the interface.
#[derive(Default)]
pub struct Shared {
    pub in_peak: AF, pub out_l: AF, pub out_r: AF, pub gate_open: AF, pub limit: AF,
    pub loop_state: AtomicU32, pub loop_pos: AF, pub loop_secs: AF, pub loop_turn: AtomicU32, pub loop_gone: AtomicBool, pub layers: [LayerPub; LAYERS],
    pub beat: AtomicU32, pub beat_in_bar: AtomicU32,
    pub play_frames: AtomicU32, pub play_ended: AtomicBool,
    pub underruns: AtomicU32, pub latency: AF, /** Safety margin in ms for this output, and how much more the current run has needed. */ pub margin: AF, pub bump: AF, pub tuner: AtomicBool,
}
#[derive(Clone, Copy, Debug, PartialEq)] pub enum LoopCmd { Main, Stop, Undo, Restore, Clear }
pub enum Msg {
    Chain(Chain), Volume(f32), Mute(bool), Metro { on: bool, bpm: f32, beats: u8, vol: f32 }, Loop(LoopCmd), Layer(usize, Edit), LoopVol(f32), TunerMute(bool),
    Ir(Option<Box<Fir>>), Input(Option<Box<InputSrc>>), Rec(Option<Box<Producer<Fr>>>), Play(Option<Box<Consumer<Fr>>>),
}

fn db(x: f32) -> f32 { 10f32.powf(x / 20.0) }

#[derive(Clone, Copy, Default)]
struct Bq { b0: f64, b1: f64, b2: f64, a1: f64, a2: f64, z1: f64, z2: f64 }
impl Bq {
    #[inline] fn run(&mut self, x: f32) -> f32 { let x = x as f64; let y = self.b0 * x + self.z1; self.z1 = self.b1 * x - self.a1 * y + self.z2; self.z2 = self.b2 * x - self.a2 * y; y as f32 }
    fn set(&mut self, c: [f64; 6]) { let a = c[3]; self.b0 = c[0] / a; self.b1 = c[1] / a; self.b2 = c[2] / a; self.a1 = c[4] / a; self.a2 = c[5] / a }
    fn w(sr: f32, f: f32, q: f32) -> (f64, f64) { let w = 2.0 * std::f64::consts::PI * (f.min(sr * 0.45) as f64) / sr as f64; (w.cos(), w.sin() / (2.0 * q as f64)) }
    fn lp(&mut self, sr: f32, f: f32, q: f32) { let (c, a) = Self::w(sr, f, q); self.set([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a]) }
    fn hp(&mut self, sr: f32, f: f32, q: f32) { let (c, a) = Self::w(sr, f, q); self.set([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a]) }
    fn peak(&mut self, sr: f32, f: f32, q: f32, g: f32) { let (c, a) = Self::w(sr, f, q); let g = 10f64.powf(g as f64 / 40.0); self.set([1.0 + a * g, -2.0 * c, 1.0 - a * g, 1.0 + a / g, -2.0 * c, 1.0 - a / g]) }
    fn shelf(&mut self, sr: f32, f: f32, g: f32, high: bool) {
        let (c, a) = Self::w(sr, f, 0.707); let g = 10f64.powf(g as f64 / 40.0); let s = 2.0 * g.sqrt() * a; let h = if high { -1.0 } else { 1.0 };
        self.set([g * ((g + 1.0) - h * (g - 1.0) * c + s), h * 2.0 * g * ((g - 1.0) - h * (g + 1.0) * c), g * ((g + 1.0) - h * (g - 1.0) * c - s),
                  (g + 1.0) + h * (g - 1.0) * c + s, h * -2.0 * ((g - 1.0) + h * (g + 1.0) * c), (g + 1.0) + h * (g - 1.0) * c - s])
    }
}

/// Four-times oversampler around a nonlinearity.
#[derive(Clone, Copy, Default)]
struct Os { up: [Bq; 3], dn: [Bq; 3] }
impl Os {
    fn set(&mut self, sr: f32) { for (i, q) in [0.518, 0.707, 1.932].into_iter().enumerate() { self.up[i].lp(sr * 4.0, sr * 0.42, q); self.dn[i].lp(sr * 4.0, sr * 0.42, q) } }
    #[inline] fn run(&mut self, x: f32, mut f: impl FnMut(f32) -> f32) -> f32 {
        let mut y = 0.0;
        for i in 0..4 {
            let mut v = if i == 0 { x * 4.0 } else { 0.0 };
            for b in &mut self.up { v = b.run(v) } v = f(v); for b in &mut self.dn { v = b.run(v) }
            if i == 0 { y = v }
        }
        y
    }
}

pub struct Fir { h: Vec<f32>, hist: Vec<f32>, pos: usize }
impl Fir {
    pub fn new(ir: &[f32]) -> Self { let mut h = ir.to_vec(); h.reverse(); let n = h.len(); Fir { h, hist: vec![0.0; n * 2], pos: 0 } }
    #[inline] fn run(&mut self, x: f32) -> f32 {
        let n = self.h.len(); if n == 0 { return x }
        self.hist[self.pos] = x; self.hist[self.pos + n] = x; self.pos = (self.pos + 1) % n;
        let w = &self.hist[self.pos..self.pos + n]; let mut s = [0f32; 8];
        let (hc, wc) = (self.h.chunks_exact(8), w.chunks_exact(8)); let (hr, wr) = (hc.remainder(), wc.remainder());
        for (a, b) in hc.zip(wc) { for k in 0..8 { s[k] += a[k] * b[k] } }
        s.iter().sum::<f32>() + hr.iter().zip(wr).map(|(a, b)| a * b).sum::<f32>()
    }
}

/// Riffline's own dirt pedals: 0 fuzz, 1 overdrive boost, 2 high gain, 3 metalcore. Each filters, clips, then filters again.
#[derive(Clone, Copy, Default)] struct Dirt { k: usize, g: f32, out: f32, o: f32, glide: f32, pre: [Bq; 2], mid: Bq, os: Os, post: [Bq; 4] }
impl Dirt {
    fn set(&mut self, sr: f32, k: usize, c: &Chain) {
        self.k = k; self.glide = 1.0 / (0.01 * sr); self.os.set(sr); let flat = |b: &mut Bq| b.set([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]); let (p, q) = (&mut self.pre, &mut self.post);
        let tone = |t: f32, lo: f32| lo * 2f32.powf(t * 0.3); let level;
        match k {
            0 => { self.g = db(18.0 + c.fz * 3.4); p[0].hp(sr, 45.0, 0.707); p[1].lp(sr, 3800.0, 0.6); q[0].hp(sr, 35.0, 0.707); q[1].peak(sr, 750.0, 0.7, -4.0); q[2].lp(sr, tone(c.fz_tone, 1100.0), 0.6); flat(&mut q[3]); level = c.fz_level - 0.4 }
            1 => { self.g = db(c.od * 3.0); p[0].hp(sr, 260.0, 0.5); p[1].peak(sr, 750.0, 0.7, 3.0); q[0].hp(sr, 30.0, 0.707); q[1].lp(sr, tone(c.od_tone, 1800.0), 0.6); flat(&mut q[2]); flat(&mut q[3]); level = c.od_level }
            2 => { self.g = db(16.0 + c.hg * 3.4); p[0].hp(sr, 130.0, 0.6); p[1].peak(sr, 900.0, 0.8, 4.0); q[0].hp(sr, 45.0, 0.707); q[1].peak(sr, 110.0, 0.8, 4.0); q[2].lp(sr, tone(c.hg_tone, 1900.0), 0.6); flat(&mut q[3]); level = c.hg_level }
            _ => { self.g = db(20.0 + c.mc * 3.4); p[0].hp(sr, 160.0, 0.7); p[1].peak(sr, 1300.0, 0.8, 5.0); q[0].peak(sr, 105.0, 0.9, 4.0 + (c.mc_low - 5.0) * 2.0); q[1].peak(sr, 520.0, 0.8, -6.0); q[2].shelf(sr, 2800.0, (c.mc_high - 5.0) * 2.0, true); q[3].lp(sr, 6500.0, 0.707); level = c.mc_level }
        }
        self.mid.hp(sr * 4.0, 90.0, 0.6); self.out = db((level - 5.0) * 3.0) * if level < 0.05 { 0.0 } else { 1.0 };
    }
    #[inline] fn run(&mut self, x: f32) -> f32 {
        let h = self.pre[0].run(x); let h = self.pre[1].run(h) * self.g; let (k, mid) = (self.k, &mut self.mid);
        let mut y = self.os.run(h, |s| match k { 0 => (s + 0.25).clamp(-0.55, 1.0) - 0.25, 1 => if s > 0.0 { s / (1.0 + s) } else { s / (1.0 - 0.7 * s) }, _ => (mid.run(s.tanh()) * if k == 2 { 3.0 } else { 5.0 }).tanh() });
        if k == 1 { y = x * 0.55 + y * 0.5 } for b in &mut self.post { y = b.run(y) } self.o += (self.out - self.o) * self.glide; y * self.o * DIRT[k]
    }
    /// Forgets the last notes, so a pedal that has been off doesn't let them out when it comes back.
    fn clear(&mut self) { for b in self.pre.iter_mut().chain(self.post.iter_mut()).chain(self.os.up.iter_mut()).chain(self.os.dn.iter_mut()) { b.z1 = 0.0; b.z2 = 0.0 } self.mid.z1 = 0.0; self.mid.z2 = 0.0; self.o = self.out }
}
/// Brings each pedal at its middle settings to about the level it was fed.
const DIRT: [f32; 4] = [0.17, 1.25, 0.13, 0.14];

// Riffline's own amp voicings: input high-pass, bright shelf dB, base gain dB, stages, bias, stage high-pass, mid centre, mid dB, makeup dB.
struct Voice { hp: f32, bright: f32, base: f32, stages: usize, bias: f32, shp: f32, mf: f32, mg: f32, out: f32 }
const VOICES: [Voice; 8] = [
    Voice { hp: 70.0, bright: 4.0, base: -4.0, stages: 1, bias: 0.05, shp: 30.0, mf: 450.0, mg: -4.0, out: -6.0 },  // Glass
    Voice { hp: 60.0, bright: 1.0, base: 6.0, stages: 2, bias: 0.25, shp: 40.0, mf: 700.0, mg: 2.0, out: -16.9 },  // Tweed
    Voice { hp: 90.0, bright: 6.0, base: 3.0, stages: 2, bias: 0.18, shp: 60.0, mf: 900.0, mg: -1.0, out: -15.6 },  // Chime
    Voice { hp: 100.0, bright: 4.0, base: 11.0, stages: 2, bias: 0.15, shp: 90.0, mf: 750.0, mg: 3.0, out: -17.4 },  // Stack
    Voice { hp: 120.0, bright: 4.0, base: 16.0, stages: 3, bias: 0.12, shp: 110.0, mf: 850.0, mg: 3.5, out: -18.7 },  // Lead
    Voice { hp: 140.0, bright: 5.0, base: 22.0, stages: 3, bias: 0.08, shp: 140.0, mf: 600.0, mg: -3.0, out: -16.9 },  // Monolith
    Voice { hp: 25.0, bright: 1.0, base: 0.0, stages: 1, bias: 0.12, shp: 20.0, mf: 500.0, mg: 1.0, out: -10.7 },  // Low end
    Voice { hp: 50.0, bright: -2.0, base: -2.0, stages: 1, bias: 0.08, shp: 25.0, mf: 500.0, mg: 1.0, out: -8.9 },  // Hollow
];
#[derive(Default)]
struct AmpM { v: usize, g: f32, out: f32, mas: f32, m: f32, glide: f32, hp: Bq, br: Bq, os: Os, sh: [Bq; 3], slp: [Bq; 3], tone: [Bq; 4] }
impl AmpM {
    fn set(&mut self, sr: f32, c: &Chain) {
        self.glide = 1.0 / (0.01 * sr); self.v = c.amp as usize; let v = &VOICES[self.v];
        self.g = db(v.base + c.gain * 3.6); self.mas = db((c.master - 5.0) * 2.4) * if c.master < 0.05 { 0.0 } else { 1.0 };
        self.out = db(v.out - (c.gain - 4.0) * if v.stages == 1 { 2.2 } else { 0.7 });
        self.hp.hp(sr, v.hp, 0.707); self.br.shelf(sr, 1800.0, v.bright, true); self.os.set(sr);
        for s in &mut self.sh { s.hp(sr * 4.0, v.shp, 0.6) } for s in &mut self.slp { s.lp(sr * 4.0, 9000.0, 0.6) }
        self.tone[0].shelf(sr, 130.0, (c.bass - 5.0) * 2.6, false); self.tone[1].peak(sr, v.mf, 0.7, v.mg + (c.mid - 5.0) * 2.2);
        self.tone[2].shelf(sr, 2200.0, (c.treble - 5.0) * 2.2, true); self.tone[3].peak(sr, 4200.0, 0.8, (c.presence - 5.0) * 1.6);
    }
    #[inline] fn run(&mut self, x: f32) -> f32 {
        let v = &VOICES[self.v]; let x = self.br.run(self.hp.run(x)) * self.g;
        let (sh, slp) = (&mut self.sh, &mut self.slp); let off = v.bias.tanh();
        let mut y = self.os.run(x, |mut s| { for k in 0..v.stages { if k > 0 { s = sh[k].run(slp[k].run(s)) * 3.2 } s = (s + v.bias).tanh() - off } s });
        for t in &mut self.tone { y = t.run(y) }
        self.m += (self.mas - self.m) * self.glide; y * self.out * self.m
    }
}
// Synthesised cabinets: high-pass, thump Hz/dB, dip Hz/dB, bite Hz/dB, low-pass.
const CABS: [[f32; 8]; 6] = [
    [85.0, 130.0, 2.0, 500.0, -2.0, 2700.0, 4.0, 5600.0], [75.0, 115.0, 3.0, 420.0, -3.0, 2300.0, 3.5, 5000.0], [70.0, 105.0, 4.5, 400.0, -3.5, 2500.0, 4.5, 4700.0],
    [80.0, 95.0, 5.0, 480.0, -5.0, 3100.0, 5.0, 5200.0], [38.0, 70.0, 3.5, 380.0, -2.0, 1500.0, 2.5, 3600.0], [30.0, 100.0, 0.0, 500.0, 0.0, 3000.0, 0.0, 9000.0],
];
#[derive(Default)] struct Cab { f: [Bq; 6] }
impl Cab {
    fn set(&mut self, sr: f32, i: usize) { let c = CABS[i.min(5)]; self.f[0].hp(sr, c[0], 0.8); self.f[1].peak(sr, c[1], 1.2, c[2]); self.f[2].peak(sr, c[3], 0.9, c[4]); self.f[3].peak(sr, c[5], 1.1, c[6]); self.f[4].lp(sr, c[7], 0.541); self.f[5].lp(sr, c[7], 1.307) }
    #[inline] fn run(&mut self, mut x: f32) -> f32 { for f in &mut self.f { x = f.run(x) } x }
}

struct Delay { buf: Vec<Fr>, pos: usize }
impl Delay {
    fn new(n: usize) -> Self { Delay { buf: vec![[0.0; 2]; n.max(4)], pos: 0 } }
    #[inline] fn put(&mut self, f: Fr) { self.buf[self.pos] = f; self.pos += 1; if self.pos == self.buf.len() { self.pos = 0 } }
    #[inline] fn at(&self, d: f32, ch: usize) -> f32 { let n = self.buf.len(); let d = d.clamp(1.0, n as f32 - 2.0); let i = d as usize; let f = d - i as f32; let a = self.buf[(self.pos + n - i) % n][ch]; let b = self.buf[(self.pos + n - i - 1) % n][ch]; a + (b - a) * f }
}
struct Reverb { lines: [Vec<f32>; 8], pos: [usize; 8], lp: [f32; 8], fb: f32, pre: Delay, pd: f32, hp: [Bq; 2] }
impl Reverb {
    fn new(sr: f32) -> Self {
        let l = [0.0297, 0.0371, 0.0411, 0.0437, 0.0533, 0.0617, 0.0683, 0.0797]; let mut hp = [Bq::default(); 2]; for h in &mut hp { h.hp(sr, 140.0, 0.7) }
        Reverb { lines: l.map(|t| vec![0.0; (t * sr) as usize | 1]), pos: [0; 8], lp: [0.0; 8], fb: 0.8, pre: Delay::new((sr * 0.05) as usize), pd: sr * 0.018, hp }
    }
    #[inline] fn run(&mut self, x: Fr) -> Fr {
        self.pre.put(x); let i = [self.hp[0].run(self.pre.at(self.pd, 0)), self.hp[1].run(self.pre.at(self.pd, 1))];
        let mut v = [0f32; 8]; for k in 0..8 { let o = self.lines[k][self.pos[k]]; self.lp[k] += (o - self.lp[k]) * 0.45; v[k] = self.lp[k] }
        let out = [(v[0] - v[2] + v[4] - v[6]) * 0.42, (v[1] - v[3] + v[5] - v[7]) * 0.42];
        for (s, n) in [(1usize, 8usize), (2, 8), (4, 8)] { let mut a = 0; while a < n { if a & s == 0 { let (p, q) = (v[a], v[a + s]); v[a] = p + q; v[a + s] = p - q } a += 1 } }
        for k in 0..8 { let p = self.pos[k]; self.lines[k][p] = i[k & 1] * 0.5 + v[k] * 0.353_553 * self.fb; self.pos[k] = if p + 1 == self.lines[k].len() { 0 } else { p + 1 } }
        out
    }
}

/// Peak limiter: instant attack, smooth release. Output can never pass the ceiling.
struct Limiter { env: f32, rel: f32 }
impl Limiter {
    const CEIL: f32 = 0.94;
    #[inline] fn run(&mut self, f: Fr) -> (Fr, f32) {
        let p = f[0].abs().max(f[1].abs()); self.env = if p > self.env { p } else { self.env + (p - self.env) * self.rel };
        let g = if self.env > Self::CEIL { Self::CEIL / self.env } else { 1.0 }; ([f[0] * g, f[1] * g], g)
    }
}

pub const EMPTY: u32 = 0; pub const REC: u32 = 1; pub const PLAY: u32 = 2; pub const DUB: u32 = 3; pub const STOPPED: u32 = 4;
const LOOP_SECS: f32 = 60.0; pub const LAYERS: usize = 8; pub const PEAKS: usize = 48;
#[derive(Clone, Copy, PartialEq)] struct Play { speed: f64, rev: bool, off: f64 }
/// One recorded pass. Frames outside `start..start + filled` have not been written yet and read as silence.
struct Layer { buf: Vec<Fr>, live: bool, order: u32, start: usize, filled: usize, vol: f32, mute: bool, cur: Play, want: Play, g: f32, peaks: [f32; PEAKS] }
const AS_PLAYED: Play = Play { speed: 1.0, rev: false, off: 0.0 };
impl Layer {
    fn new(n: usize) -> Self { Layer { buf: vec![[0.0; 2]; n], live: false, order: 0, start: 0, filled: 0, vol: 1.0, mute: false, cur: AS_PLAYED, want: AS_PLAYED, g: 0.0, peaks: [0.0; PEAKS] } }
    fn begin(&mut self, start: usize, order: u32) { self.live = true; self.order = order; self.start = start; self.filled = 0; self.vol = 1.0; self.mute = false; self.cur = AS_PLAYED; self.want = AS_PLAYED; self.g = 1.0; self.peaks = [0.0; PEAKS] }
    #[inline] fn at(&self, i: usize, len: usize) -> Fr { let d = if i >= self.start { i - self.start } else { i + len - self.start }; if d < self.filled { self.buf[i] } else { [0.0; 2] } }
    #[inline] fn add(&mut self, i: usize, len: usize, x: Fr) { let d = if i >= self.start { i - self.start } else { i + len - self.start }; if d < self.filled { let b = &mut self.buf[i]; b[0] += x[0]; b[1] += x[1] } else { self.buf[i] = x; self.filled = d + 1 } }
    /// Fades out before a change of speed, direction or timing, then back in, so edits never click.
    #[inline] fn run(&mut self, clock: usize, len: usize, k: f32) -> Fr {
        let moving = self.cur != self.want; let t = if !self.live || self.mute || moving { 0.0 } else { self.vol }; self.g += (t - self.g) * k;
        if self.g < 1e-3 { if moving { self.cur = self.want } if t == 0.0 { return [0.0; 2] } }
        let l = len as f64; let mut p = (clock as f64 * self.cur.speed - self.cur.off).rem_euclid(l); if self.cur.rev { p = (l - 1.0 - p).rem_euclid(l) }
        let i = (p as usize).min(len - 1); let fr = (p - i as f64) as f32; let a = self.at(i, len); if fr < 1e-6 { return [a[0] * self.g, a[1] * self.g] }
        let b = self.at(if i + 1 == len { 0 } else { i + 1 }, len); [(a[0] + (b[0] - a[0]) * fr) * self.g, (a[1] + (b[1] - a[1]) * fr) * self.g]
    }
    /// A small picture of the layer, sampled sparsely so it is safe on the audio thread.
    fn draw(&mut self, len: usize) { let step = (len / (PEAKS * 160)).max(1); let mut p = [0f32; PEAKS]; let mut i = 0; while i < len { let f = self.at(i, len); let b = &mut p[i * PEAKS / len]; *b = b.max(f[0].abs()).max(f[1].abs()); i += step } self.peaks = p }
}
#[derive(Clone, Copy, Debug, PartialEq)] pub enum Edit { Vol(f32), Mute(bool), Speed(f32), Reverse(bool), Nudge(f32), Delete }
/// `gone[..ng]` are deleted layers, newest last. `kept` marks the layers of a cleared loop. Both can be brought back until their audio is recorded over.
struct Looper { ly: Vec<Layer>, len: usize, clock: usize, state: u32, vol: f32, vol_t: f32, g: f32, dub: Option<usize>, dg: f32, count: u32, gone: [usize; LAYERS], ng: usize, kept: u32, klen: usize, wipe: bool }
impl Looper {
    fn new(sr: f32) -> Self { let n = ((sr * LOOP_SECS) as usize).min(5_760_000); Looper { ly: (0..LAYERS).map(|_| Layer::new(n)).collect(), len: 0, clock: 0, state: EMPTY, vol: 0.9, vol_t: 0.9, g: 0.0, dub: None, dg: 0.0, count: 0, gone: [0; LAYERS], ng: 0, kept: 0, klen: 0, wipe: false } }
    fn pos(&self) -> usize { if self.len == 0 { 0 } else { self.clock % self.len } }
    fn live(&self) -> usize { self.ly.iter().filter(|l| l.live).count() }
    fn close(&mut self, sr: f32) {
        if (self.len as f32) < sr * 0.2 { self.reset(); return }
        let n = (sr * 0.004) as usize; let l = &mut self.ly[0]; l.filled = self.len; for i in 0..n { let g = i as f32 / n as f32; let e = self.len - 1 - i; for c in 0..2 { l.buf[i][c] *= g; l.buf[e][c] *= g } }
        l.draw(self.len); self.clock = 0; self.state = PLAY;
    }
    fn silence(&mut self) { for l in &mut self.ly { l.live = false; l.g = 0.0 } self.len = 0; self.clock = 0; self.dub = None; self.dg = 0.0; self.g = 0.0; self.wipe = false }
    fn reset(&mut self) { self.silence(); self.state = EMPTY; self.ng = 0; self.kept = 0 }
    /// Empties the looper. The sound fades over a few milliseconds, and the audio stays put so it can be brought back.
    fn clear(&mut self) {
        match self.state { EMPTY => return, REC => { self.reset(); return } _ => {} }
        if let Some(d) = self.dub.take() { let n = self.len; self.ly[d].draw(n) }
        self.kept = (0..LAYERS).filter(|i| self.ly[*i].live).fold(0, |m, i| m | 1 << i); self.klen = self.len; self.state = EMPTY; self.wipe = true;
    }
    fn restore(&mut self) {
        if self.state != EMPTY { if self.ng > 0 { self.ng -= 1; let i = self.gone[self.ng]; self.ly[i].live = true } return }
        if self.kept == 0 { return } self.silence(); for i in 0..LAYERS { if self.kept >> i & 1 == 1 { self.ly[i].live = true } } self.kept = 0; self.len = self.klen; self.state = PLAY;
    }
    fn can_restore(&self) -> bool { if self.state == EMPTY { self.kept != 0 } else { self.ng > 0 } }
    fn end_dub(&mut self, to: u32, sr: f32) {
        self.state = to; if let Some(d) = self.dub { if (self.ly[d].filled as f32) < sr * 0.08 && self.live() > 1 { self.ly[d].live = false; self.dub = None; self.dg = 0.0; self.count -= 1 } }
    }
    /// A free slot, reusing the oldest deleted layer's only when nothing else is left.
    fn slot(&self) -> Option<usize> { (0..LAYERS).find(|i| !self.ly[*i].live && !self.gone[..self.ng].contains(i)).or_else(|| (self.ng > 0).then(|| self.gone[0])) }
    fn delete(&mut self, i: usize) {
        if !self.ly[i].live { return } if self.live() == 1 { self.clear(); return }
        if self.dub == Some(i) { self.dub = None; self.dg = 0.0; if self.state == DUB { self.state = PLAY } self.ly[i].draw(self.len) } self.ly[i].live = false; self.gone[self.ng] = i; self.ng += 1;
    }
    fn edit(&mut self, i: usize, e: Edit, sr: f32) {
        if self.state == EMPTY || self.state == REC || i >= LAYERS || !self.ly[i].live { return }
        if self.dub == Some(i) && matches!(e, Edit::Speed(_) | Edit::Reverse(_) | Edit::Nudge(_)) { return } let l = &mut self.ly[i];
        match e { Edit::Vol(v) => l.vol = v.clamp(0.0, 1.5), Edit::Mute(m) => l.mute = m, Edit::Speed(s) => l.want.speed = s as f64, Edit::Reverse(r) => l.want.rev = r, Edit::Nudge(s) => l.want.off = (s.clamp(-0.25, 0.25) * sr).round() as f64, Edit::Delete => self.delete(i) }
    }
    fn cmd(&mut self, c: LoopCmd, sr: f32) {
        match (c, self.state) {
            (LoopCmd::Main, EMPTY) => { self.reset(); self.count = 1; self.ly[0].begin(0, 1); self.state = REC }
            (LoopCmd::Main, REC) => self.close(sr),
            (LoopCmd::Main, PLAY) => if let Some(i) = self.slot() { if self.ng > 0 && self.gone[0] == i { self.gone.copy_within(1.., 0); self.ng -= 1 } if let Some(d) = self.dub { let n = self.len; self.ly[d].draw(n) } self.count += 1; let (p, n) = (self.pos(), self.count); self.ly[i].begin(p, n); self.dub = Some(i); self.dg = 0.0; self.state = DUB },
            (LoopCmd::Main, DUB) => self.end_dub(PLAY, sr),
            (LoopCmd::Main, _) => { self.clock = 0; self.state = PLAY }
            (LoopCmd::Stop, REC) => { self.close(sr); if self.state == PLAY { self.state = STOPPED } }
            (LoopCmd::Stop, PLAY) => self.state = STOPPED,
            (LoopCmd::Stop, DUB) => self.end_dub(STOPPED, sr),
            (LoopCmd::Undo, PLAY | DUB | STOPPED) if self.live() > 1 => { let i = (0..LAYERS).filter(|i| self.ly[*i].live).max_by_key(|i| self.ly[*i].order).unwrap(); self.delete(i) }
            (LoopCmd::Restore, _) => self.restore(),
            (LoopCmd::Clear, _) => self.clear(),
            _ => {}
        }
    }
    #[inline] fn run(&mut self, x: Fr, sr: f32) -> Fr {
        match self.state {
            REC => { let l = &mut self.ly[0]; if self.len < l.buf.len() { l.buf[self.len] = x; self.len += 1 } if self.len == self.ly[0].buf.len() { self.close(sr) } [0.0; 2] }
            EMPTY if !self.wipe => [0.0; 2],
            _ => {
                let on = matches!(self.state, PLAY | DUB); self.g += ((on as u8 as f32) - self.g) * 0.004; self.vol += (self.vol_t - self.vol) * 0.002; if self.wipe && self.g < 1e-3 { self.silence(); return [0.0; 2] } if self.len == 0 || self.g < 1e-4 && !on && self.dub.is_none() { return [0.0; 2] }
                let (n, c) = (self.len, self.clock); let mut o = [0.0; 2]; for l in &mut self.ly { if l.live || l.g > 1e-3 { let f = l.run(c, n, 0.006); o[0] += f[0]; o[1] += f[1] } }
                if let Some(d) = self.dub {
                    let t = (self.state == DUB) as u8 as f32; self.dg += (t - self.dg) * 0.01; let p = c % n; self.ly[d].add(p, n, [x[0] * self.dg, x[1] * self.dg]);
                    if t == 0.0 && self.dg < 1e-3 { self.dub = None; self.ly[d].draw(n) }
                }
                self.clock += 1; if self.clock >= n * 4 { self.clock = 0 }
                [o[0] * self.vol * self.g, o[1] * self.vol * self.g]
            }
        }
    }
    /// Carries a loop over to a new sample rate. Runs off the audio thread.
    fn moved(&self, from: f32, to: f32) -> Looper {
        let mut n = Looper::new(to); n.vol = self.vol_t; n.vol_t = self.vol_t; let conv = |v: &[Fr]| crate::resample::offline(v, from as f64, to as f64);
        if self.state == REC { let v = conv(&self.ly[0].buf[..self.len]); let k = v.len().min(n.ly[0].buf.len() - 1); n.ly[0].begin(0, 1); n.ly[0].buf[..k].copy_from_slice(&v[..k]); n.len = k; n.count = 1; n.state = REC; return n }
        let len = if self.state == EMPTY { self.klen } else { self.len }; if len == 0 || self.state == EMPTY && self.kept == 0 { return n }
        n.count = self.count; n.gone = self.gone; n.ng = self.ng; n.kept = self.kept; let mut k = 0;
        for (i, (o, l)) in n.ly.iter_mut().zip(&self.ly).enumerate() {
            let kept = self.state == EMPTY && self.kept >> i & 1 == 1; if !(l.live && self.state != EMPTY || kept || self.gone[..self.ng].contains(&i)) { continue }
            let all: Vec<Fr> = (0..len).map(|i| l.at(i, len)).collect(); let v = conv(&all); k = v.len().min(o.buf.len()); o.buf[..k].copy_from_slice(&v[..k]);
            o.live = l.live && self.state != EMPTY; o.order = l.order; o.filled = k; o.vol = l.vol; o.mute = l.mute; o.want = Play { off: (l.want.off * to as f64 / from as f64).round(), ..l.want }; o.cur = o.want; o.draw(k);
        }
        if self.state == EMPTY { n.klen = k } else { n.len = k }
        n.state = if self.state == DUB { PLAY } else { self.state }; n
    }
}
struct Metro { on: bool, bpm: f32, beats: u8, vol: f32, t: f64, beat: u32, ph: f32, env: f32, f: f32 }

pub struct Dsp {
    sr: f32, rx: Consumer<Msg>, gc: Producer<Box<dyn Any + Send>>, sh: Arc<Shared>, vis: Producer<f32>, tune: Producer<f32>,
    input: Option<Box<InputSrc>>, rec: Option<Box<Producer<Fr>>>, play: Option<Box<Consumer<Fr>>>, ir: Option<Box<Fir>>, period: f64, extra: f64, seen_under: u32,
    c: Chain, next: Option<Chain>, dip: f32, vol: f32, vol_t: f32, mute: bool, tuner_mute: bool, tm: f32, trim: f32,
    dc: [Bq; 2], gate_env: f32, gate_g: f32, comp_env: f32, dhp: Bq, dlp: Bq, dos: Os, dirt: [Dirt; 4], dlev: f32, tph: f32, tdep: f32, amp: AmpM, cab: Cab, eq: [[Bq; 5]; 2],
    cho: Delay, cph: f32, cmix: f32, del: Delay, dlen: f32, dmix: f32, dfl: [f32; 2], rev: Reverb, rmix: f32,
    lp: Looper, metro: Metro, l1: Limiter, l2: Limiter, scratch: Vec<Fr>,
}
impl Dsp {
    pub fn new(rx: Consumer<Msg>, gc: Producer<Box<dyn Any + Send>>, sh: Arc<Shared>, vis: Producer<f32>, tune: Producer<f32>) -> Self {
        let sr = 48000.0;
        let mut d = Dsp { sr, rx, gc, sh, vis, tune, input: None, rec: None, play: None, ir: None, period: 480.0, extra: 0.0, seen_under: 0,
            c: Chain::default(), next: None, dip: 1.0, vol: 0.0, vol_t: 0.0, mute: false, tuner_mute: false, tm: 1.0, trim: 1.0,
            dc: Default::default(), gate_env: 0.0, gate_g: 1.0, comp_env: 0.0, dhp: Bq::default(), dlp: Bq::default(), dos: Os::default(), dirt: Default::default(), dlev: 1.0, tph: 0.0, tdep: 0.0, amp: AmpM::default(), cab: Cab::default(), eq: Default::default(),
            cho: Delay::new(4), cph: 0.0, cmix: 0.0, del: Delay::new(4), dlen: 0.0, dmix: 0.0, dfl: [0.0; 2], rev: Reverb::new(sr), rmix: 0.0,
            lp: Looper::new(sr), metro: Metro { on: false, bpm: 100.0, beats: 4, vol: 0.5, t: 0.0, beat: 0, ph: 0.0, env: 0.0, f: 1000.0 },
            l1: Limiter { env: 0.0, rel: 0.0 }, l2: Limiter { env: 0.0, rel: 0.0 }, scratch: vec![[0.0; 2]; 16384] };
        d.rebuild(); d
    }
    fn rebuild(&mut self) {
        let sr = self.sr; for d in &mut self.dc { d.hp(sr, 18.0, 0.707) }
        self.cho = Delay::new((sr * 0.06) as usize); self.del = Delay::new((sr * 1.3) as usize); self.rev = Reverb::new(sr); self.dlen = self.c.delay_ms * 0.001 * sr;
        let r = 1.0 - (-1.0 / (0.12 * sr)).exp(); self.l1.rel = r; self.l2.rel = r; self.tone();
    }
    /// Called off the hot path, before a stream starts. A recorded loop is carried over to the new rate.
    pub fn set_rate(&mut self, sr: f32, period: f64, extra: f64) {
        self.period = period; self.extra = extra;
        if (sr - self.sr).abs() > 0.5 {
            self.lp = self.lp.moved(self.sr, sr); self.sr = sr; self.rebuild();
        }
        if let Some(i) = &mut self.input { i.configure(sr as f64, period, extra + self.sh.margin.get() as f64) }
        self.vol = 0.0; self.hush();
    }
    /// Forgets old echoes and reverb, so they can't sound when the output starts again. Never called while it's playing.
    fn hush(&mut self) { for b in self.dc.iter_mut().chain(self.eq.iter_mut().flatten()).chain(self.rev.hp.iter_mut()) { b.z1 = 0.0; b.z2 = 0.0 } self.del.buf.fill([0.0; 2]); self.cho.buf.fill([0.0; 2]); self.rev.pre.buf.fill([0.0; 2]); for l in &mut self.rev.lines { l.fill(0.0) } self.rev.lp = [0.0; 8]; self.dfl = [0.0; 2] }
    fn tone(&mut self) {
        let (sr, c) = (self.sr, self.c);
        self.dhp.hp(sr, 320.0, 0.5); self.dlp.lp(sr, 900.0 * 2f32.powf(c.drive_tone * 0.32), 0.6); self.dos.set(sr); for (k, d) in self.dirt.iter_mut().enumerate() { d.set(sr, k, &c) } self.amp.set(sr, &c); self.cab.set(sr, c.cab as usize);
        for e in &mut self.eq { e[0].shelf(sr, 100.0, c.eq[0], false); e[1].peak(sr, 300.0, 0.9, c.eq[1]); e[2].peak(sr, 900.0, 0.9, c.eq[2]); e[3].peak(sr, 2700.0, 0.9, c.eq[3]); e[4].shelf(sr, 6500.0, c.eq[4], true) }
        self.rev.fb = 0.70 + c.reverb_size * 0.027;
    }
    /// Silences the memory of pedals that have just been switched on.
    fn fresh(&mut self, was: &Chain) {
        let (c, full) = (self.c, was.mode == 2); let z = |b: &mut Bq| { b.z1 = 0.0; b.z2 = 0.0 };
        for (d, (on, before)) in self.dirt.iter_mut().zip([(c.fz_on, was.fz_on), (c.od_on, was.od_on), (c.hg_on, was.hg_on), (c.mc_on, was.mc_on)]) { if on && !(before && full) { d.clear() } }
        if c.drive_on && !(was.drive_on && full) { z(&mut self.dhp); z(&mut self.dlp); for b in self.dos.up.iter_mut().chain(self.dos.dn.iter_mut()) { z(b) } }
    }
    fn bin(&mut self, x: Box<dyn Any + Send>) { if let Err(e) = self.gc.push(x) { std::mem::forget(e) } }
    pub fn handle(&mut self, m: Msg) {
        match m {
            Msg::Chain(c) => if c.switches() != self.c.switches() || self.next.is_some() { self.next = Some(c) } else { self.c = c; self.tone() },
            Msg::Volume(v) => self.vol_t = v, Msg::Mute(m) => self.mute = m, Msg::TunerMute(m) => self.tuner_mute = m,
            Msg::Metro { on, bpm, beats, vol } => { let m = &mut self.metro; if on && !m.on { m.t = 0.0; m.beat = 0 } m.on = on; m.bpm = bpm; m.beats = beats.max(1); m.vol = vol }
            Msg::Loop(c) => { self.lp.cmd(c, self.sr); self.publish() }
            Msg::Layer(i, e) => { self.lp.edit(i, e, self.sr); self.publish() }
            Msg::LoopVol(v) => self.lp.vol_t = v,
            Msg::Ir(i) => { if let Some(o) = std::mem::replace(&mut self.ir, i) { self.bin(o) } }
            Msg::Input(mut i) => { if let Some(n) = &mut i { n.configure(self.sr as f64, self.period, self.extra + self.sh.margin.get() as f64) } self.seen_under = 0; if let Some(o) = std::mem::replace(&mut self.input, i) { self.bin(o) } }
            Msg::Rec(r) => { if let Some(o) = std::mem::replace(&mut self.rec, r) { self.bin(o) } }
            Msg::Play(p) => { self.sh.play_frames.store(0, Relaxed); self.sh.play_ended.store(p.is_none(), Relaxed); if let Some(o) = std::mem::replace(&mut self.play, p) { self.bin(o) } }
        }
    }
    fn publish(&self) {
        let (l, s) = (&self.lp, &self.sh); s.loop_state.store(l.state, Relaxed); let len = if l.state == EMPTY { 0 } else { l.len }; s.loop_secs.set(len as f32 / self.sr); s.loop_gone.store(l.can_restore(), Relaxed);
        s.loop_pos.set(if len > 0 && l.state != REC { l.pos() as f32 / l.len as f32 } else { 0.0 }); s.loop_turn.store(if l.len > 0 { (l.clock / l.len) as u32 } else { 0 }, Relaxed);
        for (i, (y, p)) in l.ly.iter().zip(&s.layers).enumerate() {
            let rec = l.state == REC && i == 0 || l.state == DUB && l.dub == Some(i); p.on.store(if !y.live || l.state == EMPTY { 0 } else if rec { 2 } else { 1 }, Relaxed); if !y.live { continue }
            p.order.store(y.order, Relaxed); p.vol.set(y.vol); p.mute.store(y.mute, Relaxed); p.speed.set(y.want.speed as f32); p.rev.store(y.want.rev, Relaxed); p.nudge.set(y.want.off as f32 / self.sr); for (a, b) in p.peaks.0.iter().zip(&y.peaks) { a.set(*b) }
        }
    }
    pub fn rate(&self) -> f32 { self.sr }

    #[inline] fn voice(&mut self, f: Fr) -> Fr {
        let c = &self.c; let k = 1.0 / (0.01 * self.sr);
        self.trim += (db(c.trim) - self.trim) * k;
        let mut f = [self.dc[0].run(f[0]) * self.trim, self.dc[1].run(f[1]) * self.trim];
        if c.gate_on {
            let p = f[0].abs().max(f[1].abs()); self.gate_env = if p > self.gate_env { p } else { self.gate_env * (1.0 - 1.0 / (0.05 * self.sr)) };
            let th = db(c.gate); let open = self.gate_env > if self.gate_g > 0.5 { th * 0.6 } else { th };
            let t = if open { 1.0 } else { 0.0 }; self.gate_g += (t - self.gate_g) * if open { 1.0 / (0.001 * self.sr) } else { 1.0 / (0.06 * self.sr) };
            f[0] *= self.gate_g; f[1] *= self.gate_g;
        } else { self.gate_g = 1.0 }
        if c.mode == 0 { // Echoes and reverb die away unheard, or the last ones would turn up when effects come back.
            let e = [self.del.at(self.dlen, 0), self.del.at(self.dlen, 1)]; for i in 0..2 { self.dfl[i] += (e[i] - self.dfl[i]) * 0.38 } let fb = (c.delay_fb * 0.01).min(0.6);
            self.del.put([self.dfl[1] * fb, self.dfl[0] * fb]); self.rev.run([0.0; 2]); self.cho.put([0.0; 2]); return f
        }
        if c.comp_on {
            let p = f[0].abs().max(f[1].abs()); let a = if p > self.comp_env { 1.0 / (0.004 * self.sr) } else { 1.0 / (0.12 * self.sr) }; self.comp_env += (p - self.comp_env) * a;
            let th = db(-14.0 - c.comp * 2.4); let g = if self.comp_env > th { (th / self.comp_env).powf(0.72) } else { 1.0 }; let m = g * db(c.comp * 1.15);
            f[0] *= m; f[1] *= m;
        }
        if c.mode == 2 {
            let mut x = (f[0] + f[1]) * 0.5;
            self.dlev += (db((c.drive_level - 5.0) * 3.0) - self.dlev) * k;
            if c.drive_on { let g = db(4.0 + c.drive * 3.4); let h = self.dhp.run(x); let d = self.dos.run(h * g, |s| s / (1.0 + s.abs())); x = (x * 0.35 + self.dlp.run(d) * 0.4) * self.dlev }
            for (d, on) in self.dirt.iter_mut().zip([c.fz_on, c.od_on, c.hg_on, c.mc_on]) { if on { x = d.run(x) } }
            x = self.amp.run(x);
            if c.cab_on { x = match (&mut self.ir, c.cab) { (Some(i), 6) => i.run(x), _ => self.cab.run(x) } }
            f = [x, x];
        }
        if c.eq_on { for ch in 0..2 { for b in &mut self.eq[ch] { f[ch] = b.run(f[ch]) } } }
        self.tdep += (if c.tr_on { c.tr_depth * 0.09 } else { 0.0 } - self.tdep) * k;
        if self.tdep > 1e-4 { self.tph = (self.tph + c.tr_rate / self.sr).fract(); let g = 1.0 - self.tdep * (0.5 - 0.5 * (2.0 * PI * self.tph).cos()); f[0] *= g; f[1] *= g } else { self.tph = 0.0 }
        let mix = |on: bool, m: f32| if on { m * 0.01 } else { 0.0 };
        self.cmix += (mix(c.chorus_on, c.chorus_mix) - self.cmix) * k; self.cho.put(f);
        if self.cmix > 1e-4 {
            self.cph = (self.cph + c.chorus_rate / self.sr).fract(); let d = c.chorus_depth * 0.00035 * self.sr; let b = 0.011 * self.sr;
            let w = [self.cho.at(b + d * (2.0 * PI * self.cph).sin(), 0), self.cho.at(b + d * (2.0 * PI * self.cph).cos(), 1)];
            for i in 0..2 { f[i] = f[i] * (1.0 - self.cmix * 0.3) + w[i] * self.cmix }
        }
        self.dmix += (mix(c.delay_on, c.delay_mix) - self.dmix) * k; self.dlen += (c.delay_ms * 0.001 * self.sr - self.dlen) * (1.0 / (0.12 * self.sr));
        let e = [self.del.at(self.dlen, 0), self.del.at(self.dlen, 1)]; for i in 0..2 { self.dfl[i] += (e[i] - self.dfl[i]) * 0.38 }
        let (fb, on) = (c.delay_fb * 0.01, c.delay_on as u8 as f32);
        self.del.put([f[0] * on + self.dfl[1] * fb, f[1] * on * 0.6 + self.dfl[0] * fb]);
        f[0] += e[0] * self.dmix; f[1] += e[1] * self.dmix;
        self.rmix += (mix(c.reverb_on, c.reverb_mix) - self.rmix) * k; let r = self.rev.run(f);
        [f[0] + r[0] * self.rmix * 1.3, f[1] + r[1] * self.rmix * 1.3]
    }

    pub fn process(&mut self, out: &mut [Fr]) { while let Ok(m) = self.rx.pop() { self.handle(m) } for chunk in out.chunks_mut(16384) { self.block(chunk) } }
    fn block(&mut self, out: &mut [Fr]) {
        let mut buf = std::mem::take(&mut self.scratch); let n = out.len();
        match &mut self.input { Some(i) => { i.pull(&mut buf[..n]); let u = i.underruns; self.sh.latency.set(i.latency_ms()); self.sh.bump.set(i.bump_ms()); if u != self.seen_under { self.sh.underruns.fetch_add(u - self.seen_under, Relaxed); self.seen_under = u } } None => buf[..n].fill([0.0; 2]) }
        let (mut ip, mut ol, mut or, mut lim) = (0f32, 0f32, 0f32, 1f32); let sr = self.sr; let ks = 1.0 / (0.012 * sr); let kd = 1.0 / (0.004 * sr);
        let tuning = self.sh.tuner.load(Relaxed);
        for i in 0..n {
            let x = buf[i]; ip = ip.max(x[0].abs()).max(x[1].abs()); if tuning { let _ = self.tune.push((x[0] + x[1]) * 0.5); }
            if self.next.is_some() { self.dip -= kd; if self.dip <= 0.0 { self.dip = 0.0; let was = self.c; self.c = self.next.take().unwrap(); self.tone(); self.fresh(&was) } } else if self.dip < 1.0 { self.dip = (self.dip + kd).min(1.0) }
            let mut f = self.voice(x);
            if !(f[0].is_finite() && f[1].is_finite()) { f = [0.0; 2]; self.rebuild_state() }
            let tm = if self.tuner_mute && tuning { 0.0 } else { 1.0 }; self.tm += (tm - self.tm) * ks; let g = self.dip * self.tm; f = [f[0] * g, f[1] * g];
            let l = self.lp.run(f, sr); let (m, _) = self.l1.run([f[0] + l[0], f[1] + l[1]]);
            if let Some(r) = &mut self.rec { let _ = r.push(m); }
            let mut o = m; let t = &mut self.metro;
            if t.on { if t.t <= 0.0 { let b = t.beat % t.beats as u32; t.env = 1.0; t.ph = 0.0; t.f = if b == 0 { 1650.0 } else { 1100.0 }; t.t += 60.0 / t.bpm as f64 * sr as f64; self.sh.beat_in_bar.store(b, Relaxed); self.sh.beat.fetch_add(1, Relaxed); t.beat = b + 1 } t.t -= 1.0 }
            if t.env > 1e-4 { t.ph += t.f / sr; let k = (2.0 * PI * t.ph).sin() * t.env * t.env * t.vol * 0.7; t.env *= 1.0 - 1.0 / (0.022 * sr); o[0] += k; o[1] += k }
            let mut ended = false;
            if let Some(p) = &mut self.play { match p.pop() { Ok(s) => { o[0] += s[0]; o[1] += s[1]; self.sh.play_frames.fetch_add(1, Relaxed); } Err(_) => ended = p.is_abandoned() } }
            if ended { self.sh.play_ended.store(true, Relaxed); if let Some(p) = self.play.take() { self.bin(p) } }
            let vt = if self.mute { 0.0 } else { self.vol_t }; self.vol += (vt - self.vol) * ks;
            let (o, g) = self.l2.run([o[0] * self.vol, o[1] * self.vol]); lim = lim.min(g); ol = ol.max(o[0].abs()); or = or.max(o[1].abs());
            let _ = self.vis.push((o[0] + o[1]) * 0.5); out[i] = o;
        }
        let s = &self.sh; s.in_peak.peak(ip); s.out_l.peak(ol); s.out_r.peak(or); s.gate_open.set(self.gate_g); s.limit.set(lim); self.publish(); self.scratch = buf;
    }
    /// Clears filter memory in place if a value ever goes bad.
    fn rebuild_state(&mut self) {
        let z = |b: &mut Bq| { b.z1 = 0.0; b.z2 = 0.0 };
        for b in self.dc.iter_mut().chain(self.amp.tone.iter_mut()).chain(self.amp.sh.iter_mut()).chain(self.amp.slp.iter_mut()).chain(self.amp.os.up.iter_mut()).chain(self.amp.os.dn.iter_mut())
            .chain(self.dos.up.iter_mut()).chain(self.dos.dn.iter_mut()).chain(self.cab.f.iter_mut()).chain(self.eq.iter_mut().flatten()).chain(self.rev.hp.iter_mut()) { z(b) }
        for b in [&mut self.amp.hp, &mut self.amp.br, &mut self.dhp, &mut self.dlp] { z(b) }
        for d in &mut self.dirt { for b in d.pre.iter_mut().chain(d.post.iter_mut()).chain(d.os.up.iter_mut()).chain(d.os.dn.iter_mut()) { z(b) } z(&mut d.mid) }
        self.del.buf.fill([0.0; 2]); self.cho.buf.fill([0.0; 2]); self.rev.pre.buf.fill([0.0; 2]); for l in &mut self.rev.lines { l.fill(0.0) } self.rev.lp = [0.0; 8]; self.dfl = [0.0; 2]; self.comp_env = 0.0; self.gate_env = 0.0; self.dlen = self.c.delay_ms * 0.001 * self.sr;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;
    struct Rig { d: Dsp, sh: Arc<Shared>, inp: Producer<Fr>, _g: Consumer<Box<dyn Any + Send>>, _m: Producer<Msg>, _v: Consumer<f32>, _t: Consumer<f32> }
    fn rig(sr: f32, in_rate: f64) -> Rig {
        let (m, rx) = RingBuffer::new(256); let (gp, g) = RingBuffer::new(256); let (vp, v) = RingBuffer::new(64); let (tp, t) = RingBuffer::new(64); let sh = Arc::new(Shared::default());
        let mut d = Dsp::new(rx, gp, sh.clone(), vp, tp); d.set_rate(sr, 480.0, 0.0); let (inp, c) = RingBuffer::new(200_000);
        d.handle(Msg::Input(Some(Box::new(InputSrc::new(c, in_rate, 480.0))))); d.handle(Msg::Volume(1.0)); Rig { d, sh, inp, _g: g, _m: m, _v: v, _t: t }
    }
    fn pluck(i: usize, sr: f32, a: f32) -> f32 { let t = (i as f32 / sr) % 0.8; let e = (-t * 4.0).exp(); a * e * ((2.0 * PI * 110.0 * t).sin() + 0.5 * (2.0 * PI * 220.0 * t).sin() + 0.3 * (2.0 * PI * 331.0 * t).sin()) }
    fn play(r: &mut Rig, in_rate: f32, secs: f32, f: impl Fn(usize) -> f32) -> Vec<Fr> {
        let blocks = (secs * 100.0) as usize; let mut out = vec![]; let mut n = 0; let per = (in_rate / 100.0) as usize; let ob = (r.d.sr / 100.0) as usize;
        for _ in 0..4 { for _ in 0..per { let v = f(n); let _ = r.inp.push([v, v]); n += 1 } }
        for _ in 0..blocks { for _ in 0..per { let v = f(n); let _ = r.inp.push([v, v]); n += 1 } let mut b = vec![[0.0; 2]; ob]; r.d.process(&mut b); out.extend(b) } out
    }
    fn rms(v: &[Fr]) -> f32 { (v.iter().map(|f| f[0] * f[0]).sum::<f32>() / v.len() as f32).sqrt() }

    /// Playing on an echoing sound, then a plain one for a while, must not bring the old echoes back later.
    #[test] fn old_echoes_do_not_come_back() {
        let wet = Chain { mode: 1, delay_on: true, delay_mix: 60.0, delay_fb: 60.0, reverb_on: true, reverb_mix: 60.0, ..Chain::default() }; let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(wet)); play(&mut r, 48000.0, 2.0, |i| pluck(i, 48000.0, 0.3));
        r.d.handle(Msg::Chain(Chain { mode: 0, ..wet })); play(&mut r, 48000.0, 12.0, |_| 0.0); r.d.handle(Msg::Chain(wet)); let o = play(&mut r, 48000.0, 2.0, |_| 0.0); let pk = o.iter().fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs())); assert!(pk < 0.003, "an old echo came back at {pk}");
        play(&mut r, 48000.0, 2.0, |i| pluck(i, 48000.0, 0.3)); r.d.handle(Msg::Input(None)); r.d.set_rate(48000.0, 480.0, 0.0); let o = play(&mut r, 48000.0, 2.0, |_| 0.0); let at = o.iter().enumerate().max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs())).unwrap().0; let pk = o[at][0].abs(); assert!(pk < 0.003, "an old echo came back at {pk}, {at} after the output restarted");
    }
    #[test] fn direct_mode_is_transparent() {
        for (inr, outr) in [(48000.0, 48000.0), (44100.0, 48000.0), (48000.0, 44100.0)] {
            let mut r = rig(outr, inr as f64); let o = play(&mut r, inr, 3.0, |i| 0.25 * (2.0 * PI * ((i as f64 * 440.0 / inr as f64) % 1.0) as f32).sin()); let g = rms(&o[o.len() / 2..]) / (0.25 / 2f32.sqrt());
            assert!((g - 1.0).abs() < 0.02, "gain {g} at {inr}->{outr}"); assert_eq!(r.sh.underruns.load(Relaxed), 0);
        }
    }
    /// Bluetooth on a phone may ask for up to 100 ms at once, in uneven turns. It has to settle quickly and then stay clean.
    #[test] fn big_uneven_helpings_settle() {
        for (ask, burst) in [(960usize, 192usize), (1920, 192), (2880, 480), (3840, 960), (4800, 960), (4800, 192)] {
            let (m, rx) = RingBuffer::new(256); let (gp, _g) = RingBuffer::new(256); let (vp, _v) = RingBuffer::new(64); let (tp, _t) = RingBuffer::new(64); let sh = Arc::new(Shared::default()); let _m = m;
            let mut d = Dsp::new(rx, gp, sh.clone(), vp, tp); d.set_rate(48000.0, 960.0, 0.0); sh.margin.set(10.0); let (mut inp, c) = RingBuffer::new(200_000); let mut i = InputSrc::new(c, 48000.0, burst as f64); i.roomy(); d.handle(Msg::Input(Some(Box::new(i))));
            // Time runs in 1 ms steps. The input arrives in bursts, and every other request comes 8 ms late.
            let (mut early, mut last, mut turn, mut next) = (0, 0, 0usize, 0usize);
            for ms in 0..20_000usize { if ms * 48 % burst < 48 { for _ in 0..burst { let _ = inp.push([0.1; 2]); } } if ms >= next { let mut b = vec![[0.0; 2]; ask]; d.process(&mut b); turn += 1; next = turn * ask / 48 + if turn % 2 == 1 { 8 } else { 0 } } if ms == 4000 { early = sh.underruns.load(Relaxed) } last = sh.underruns.load(Relaxed) }
            assert!(last == early && early <= 25, "asking for {ask} with bursts of {burst}: {early} gaps while settling, then {}", last - early);
        }
    }
    #[test] fn every_preset_is_finite_limited_and_similar_in_level() {
        for p in crate::settings::factory() {
            let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(p.chain)); let o = play(&mut r, 48000.0, 3.0, |i| pluck(i, 48000.0, 0.22));
            let pk = o.iter().fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs())); let l = 20.0 * rms(&o[48000..]).log10(); println!("{:18} peak {pk:.2} rms {l:.1} dB", p.name);
            assert!(o.iter().all(|f| f[0].is_finite() && f[1].is_finite())); assert!(pk <= 0.941 && pk > 0.02); assert!((-32.0..-9.0).contains(&l), "{} level {l}", p.name);
        }
    }
    #[test] fn voices_are_level_matched() {
        for amp in 0..8u8 { let l: Vec<f32> = [2.0, 4.0, 6.0, 8.0].iter().map(|g| { let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(Chain { mode: 2, amp, gain: *g, cab: if amp == 6 { 4 } else { 0 }, ..Chain::default() })); let o = play(&mut r, 48000.0, 2.4, |i| pluck(i, 48000.0, 0.22)); 20.0 * rms(&o[38400..]).log10() }).collect();
            println!("voice {amp} at gain 2/4/6/8: {l:.1?} dB"); if std::env::var("CAL").is_err() { assert!(l.iter().all(|l| (-27.0..-14.0).contains(l)), "voice {amp} {l:?}") } }
    }
    macro_rules! extreme { ($($n:ident $a:expr),*) => { $(#[test] fn $n() { extreme($a) })* } }
    extreme!(extreme_0 0, extreme_1 1, extreme_2 2, extreme_3 3, extreme_4 4, extreme_5 5, extreme_6 6, extreme_7 7);
    fn extreme(amp: u8) {
        { for hot in [false, true] {
            let v = if hot { 10.0 } else { 0.0 };
            let c = Chain { mode: 2, trim: 24.0, comp_on: true, comp: v, drive_on: true, drive: v, drive_tone: v, drive_level: 10.0, amp, gain: v, bass: v, mid: v, treble: v, presence: v, master: 10.0, cab: amp.min(5), eq_on: true, eq: [if hot { 12.0 } else { -12.0 }; 5], chorus_on: true, chorus_depth: 10.0, chorus_mix: 100.0, delay_on: true, delay_fb: 85.0, delay_mix: 100.0, reverb_on: true, reverb_size: 10.0, reverb_mix: 100.0, ..Chain::default() };
            let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(c)); let o = play(&mut r, 48000.0, 3.0, |i| pluck(i, 48000.0, 0.9)); assert!(o.iter().all(|f| f[0].abs() <= 0.941 && f[1].abs() <= 0.941));
            let o = play(&mut r, 48000.0, 20.0, |_| 0.0); assert!(rms(&o[o.len() - 4800..]) < 0.02, "tail did not decay, amp {amp}: {}", rms(&o[o.len() - 4800..]));
        } }
    }
    #[test] fn bad_input_recovers() { let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(Chain { mode: 2, ..Chain::default() })); r.d.amp.tone[0].z1 = f64::NAN; let o = play(&mut r, 48000.0, 1.0, |i| pluck(i, 48000.0, 0.2)); assert!(o.iter().all(|f| f[0].is_finite())); assert!(rms(&o[24000..]) > 0.005) }
    #[test] fn gate_silences_hiss_but_passes_notes() {
        let c = Chain { gate_on: true, gate: -50.0, ..Chain::default() }; let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(c));
        let o = play(&mut r, 48000.0, 1.5, |i| if i % 2 == 0 { 0.001 } else { -0.001 }); assert!(rms(&o[48000..]) < 1e-4);
        let o = play(&mut r, 48000.0, 1.0, |i| 0.2 * (i as f32 * 0.05).sin()); assert!(rms(&o[24000..]) > 0.1);
    }
    #[test] fn clock_drift_is_absorbed() {
        // Input runs 150 ppm fast for 5 simulated minutes.
        let mut r = rig(48000.0, 48000.0); let mut acc = 0.0f64; let mut b = vec![[0.0; 2]; 480]; for _ in 0..1920 { let _ = r.inp.push([0.1; 2]); }
        for _ in 0..30000 { acc += 480.0 * 1.00015; while acc >= 1.0 { r.inp.push([0.1; 2]).expect("backlog grew"); acc -= 1.0 } r.d.process(&mut b) }
        assert_eq!(r.sh.underruns.load(Relaxed), 0); assert!(200_000 - r.inp.slots() < 3000, "backlog {}", 200_000 - r.inp.slots());
    }
    #[test] fn dropout_recovers() { let mut r = rig(48000.0, 48000.0); play(&mut r, 48000.0, 0.5, |_| 0.1); let mut b = vec![[0.0; 2]; 480]; for _ in 0..20 { r.d.process(&mut b) } assert_eq!(r.sh.underruns.load(Relaxed), 1); let o = play(&mut r, 48000.0, 1.0, |i| 0.2 * (i as f32 * 0.05).sin()); assert!(rms(&o[24000..]) > 0.1) }
    #[test] fn looper_records_layers_undoes_and_clears() {
        let mut r = rig(48000.0, 48000.0); let s = |r: &Rig| r.sh.loop_state.load(Relaxed); let tone = |i: usize| 0.2 * (i as f32 * 0.05).sin();
        play(&mut r, 48000.0, 0.2, tone); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 1.0, tone); assert_eq!(s(&r), REC); r.d.handle(Msg::Loop(LoopCmd::Main)); assert_eq!(s(&r), PLAY);
        assert!((r.sh.loop_secs.get() - 1.0).abs() < 0.02); play(&mut r, 48000.0, 0.3, |_| 0.0); let o = play(&mut r, 48000.0, 1.0, |_| 0.0); let one = rms(&o); assert!(one > 0.08, "{one}");
        r.d.handle(Msg::Loop(LoopCmd::Main)); assert_eq!(s(&r), DUB); play(&mut r, 48000.0, 1.0, |i| 0.2 * (i as f32 * 0.013).sin()); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.2, |_| 0.0); let two = rms(&play(&mut r, 48000.0, 1.0, |_| 0.0)); assert!(two > one * 1.15, "{one} {two}");
        r.d.handle(Msg::Loop(LoopCmd::Undo)); let u = rms(&play(&mut r, 48000.0, 1.0, |_| 0.0)); assert!((u - one).abs() < one * 0.05, "{u} {one}");
        r.d.set_rate(44100.0, 441.0, 0.0); assert!((r.d.lp.len as f32 / 44100.0 - 1.0).abs() < 0.03);
        r.d.handle(Msg::Loop(LoopCmd::Clear)); assert_eq!(s(&r), EMPTY);
    }
    #[test] fn looper_layers_can_be_edited_one_at_a_time() {
        let mut r = rig(48000.0, 48000.0); let quiet = |r: &mut Rig| { play(r, 48000.0, 0.3, |_| 0.0); play(r, 48000.0, 2.0, |_| 0.0) };
        // Crossings per second show which pitch is playing.
        let hz = |o: &[Fr]| o.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count() as f32 * 48000.0 / o.len() as f32;
        let a = |i: usize| 0.2 * (2.0 * PI * 200.0 * i as f32 / 48000.0).sin(); let b = |i: usize| 0.2 * (2.0 * PI * 500.0 * i as f32 / 48000.0).sin();
        play(&mut r, 48000.0, 0.2, a); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 1.0, a); r.d.handle(Msg::Loop(LoopCmd::Main)); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.5, b); r.d.handle(Msg::Loop(LoopCmd::Main)); quiet(&mut r);
        let on = |r: &Rig| r.sh.layers.iter().filter(|l| l.on.load(Relaxed) > 0).count(); assert_eq!(on(&r), 2); assert!(r.sh.layers[1].peaks.0.iter().any(|p| p.get() > 0.1) && r.sh.layers[1].peaks.0.iter().any(|p| p.get() < 0.01), "half-length layer keeps its gap");
        r.d.handle(Msg::Layer(1, Edit::Mute(true))); let o = quiet(&mut r); assert!((hz(&o) - 200.0).abs() < 6.0, "{}", hz(&o)); let one = rms(&o);
        r.d.handle(Msg::Layer(0, Edit::Speed(2.0))); let o = quiet(&mut r); assert!((hz(&o) - 400.0).abs() < 8.0, "{}", hz(&o));
        r.d.handle(Msg::Layer(0, Edit::Speed(0.5))); let o = quiet(&mut r); assert!((hz(&o) - 100.0).abs() < 6.0, "{}", hz(&o));
        r.d.handle(Msg::Layer(0, Edit::Speed(1.0))); r.d.handle(Msg::Layer(0, Edit::Reverse(true))); r.d.handle(Msg::Layer(0, Edit::Nudge(-0.05))); r.d.handle(Msg::Layer(0, Edit::Vol(0.5))); let o = quiet(&mut r); assert!((rms(&o) - one * 0.5).abs() < one * 0.04); assert!(o.windows(2).all(|w| (w[0][0] - w[1][0]).abs() < 0.02), "no clicks");
        r.d.handle(Msg::Layer(0, Edit::Delete)); assert_eq!(on(&r), 1); assert!(rms(&quiet(&mut r)) < 1e-3, "only the muted layer is left"); r.d.handle(Msg::Loop(LoopCmd::Restore)); assert_eq!(on(&r), 2); assert!(rms(&quiet(&mut r)) > one * 0.4);
        for _ in 0..12 { r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.1, b); if r.sh.loop_state.load(Relaxed) == DUB { r.d.handle(Msg::Loop(LoopCmd::Main)) } } assert_eq!(on(&r), LAYERS); r.d.handle(Msg::Layer(99, Edit::Delete));
        for i in 0..LAYERS { r.d.handle(Msg::Layer(i, Edit::Delete)) } assert_eq!(r.sh.loop_state.load(Relaxed), EMPTY);
    }
    #[test] fn looper_clears_quietly_and_can_be_undone() {
        let tone = |i: usize| 0.3 * (2.0 * PI * 110.0 * i as f32 / 48000.0).sin(); let step = |o: &[Fr]| o.windows(2).fold(0f32, |m, w| m.max((w[1][0] - w[0][0]).abs()));
        let made = || { let mut r = rig(48000.0, 48000.0); play(&mut r, 48000.0, 0.2, tone); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 1.0, tone); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.53, |_| 0.0); r }; let st = |r: &Rig| r.sh.loop_state.load(Relaxed); let gone = |r: &Rig| r.sh.loop_gone.load(Relaxed);
        for one in [false, true] {
            let mut r = made(); let before = rms(&play(&mut r, 48000.0, 1.0, |_| 0.0)); r.d.handle(if one { Msg::Layer(0, Edit::Delete) } else { Msg::Loop(LoopCmd::Clear) }); assert_eq!(st(&r), EMPTY); let o = play(&mut r, 48000.0, 0.3, |_| 0.0); assert!(step(&o) < 0.02, "click of {}", step(&o)); assert!(rms(&o[9600..]) < 1e-5); assert!(gone(&r));
            r.d.set_rate(44100.0, 441.0, 0.0); r.d.handle(Msg::Loop(LoopCmd::Restore)); assert_eq!(st(&r), PLAY); play(&mut r, 48000.0, 0.3, |_| 0.0); let back = rms(&play(&mut r, 48000.0, 1.0, |_| 0.0)); assert!((back - before).abs() < before * 0.05, "{back} {before}"); assert!(!gone(&r));
        }
        let mut r = made(); r.d.handle(Msg::LoopVol(0.0)); let o = play(&mut r, 48000.0, 0.3, |_| 0.0); assert!(step(&o) < 0.02, "level click {}", step(&o));
        let mut r = made(); for _ in 0..7 { r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.02, |_| 0.0); r.d.handle(Msg::Loop(LoopCmd::Main)) } play(&mut r, 48000.0, 0.02, |_| 0.0); assert_eq!(r.sh.layers.iter().filter(|l| l.on.load(Relaxed) > 0).count(), 1, "double presses leave nothing behind");
        r.d.handle(Msg::Loop(LoopCmd::Clear)); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.5, tone); assert_eq!(st(&r), REC); r.d.set_rate(96000.0, 960.0, 0.0); play(&mut r, 48000.0, 0.5, tone); assert_eq!(st(&r), REC); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.01, |_| 0.0); assert!((r.sh.loop_secs.get() - 1.0).abs() < 0.05, "take survives a new output: {}", r.sh.loop_secs.get());
    }
    #[test] fn several_deleted_layers_come_back_in_order() {
        let mut r = rig(48000.0, 48000.0); let on = |r: &Rig| r.sh.layers.iter().filter(|l| l.on.load(Relaxed) > 0).count(); play(&mut r, 48000.0, 0.2, |_| 0.1); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.5, |_| 0.1); r.d.handle(Msg::Loop(LoopCmd::Main));
        for _ in 0..7 { r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.2, |_| 0.1); r.d.handle(Msg::Loop(LoopCmd::Main)); play(&mut r, 48000.0, 0.1, |_| 0.1); } assert_eq!(on(&r), 8);
        for i in [2, 5, 7] { r.d.handle(Msg::Layer(i, Edit::Delete)) } assert_eq!(on(&r), 5); r.d.handle(Msg::Loop(LoopCmd::Restore)); assert_eq!(r.sh.layers[7].on.load(Relaxed), 1); r.d.handle(Msg::Loop(LoopCmd::Restore)); assert_eq!(r.sh.layers[5].on.load(Relaxed), 1);
        r.d.handle(Msg::Loop(LoopCmd::Main)); assert_eq!(r.sh.layers[2].on.load(Relaxed), 2, "the last free slot is reused"); assert!(!r.sh.loop_gone.load(Relaxed));
    }
    fn pedal(k: usize, c: &mut Chain) -> (&mut bool, &mut f32) { match k { 0 => (&mut c.fz_on, &mut c.fz), 1 => (&mut c.od_on, &mut c.od), 2 => (&mut c.hg_on, &mut c.hg), _ => (&mut c.mc_on, &mut c.mc) } }
    #[test] fn dirt_pedals_match_their_input_level() {
        for k in 0..4 { let l: Vec<f32> = [2.0f32, 5.0, 8.0].iter().map(|g| { let mut c = Chain { mode: 2, ..Chain::default() }; *pedal(k, &mut c).1 = *g; let mut d = Dirt::default(); d.set(48000.0, k, &c); let (mut a, mut b) = (0f32, 0f32); for i in 0..96000 { let x = pluck(i, 48000.0, 0.22); let y = d.run(x); assert!(y.is_finite()); if i > 9600 { a += x * x; b += y * y } } 10.0 * (b / a).log10() }).collect(); println!("pedal {k} at 2/5/8: {l:.1?} dB over its input"); if std::env::var("CAL").is_err() { assert!(l.iter().all(|l| (-3.0..9.0).contains(l)), "pedal {k} {l:?}") } }
    }
    #[test] fn dirt_pedals_add_grit_in_the_whole_chain() {
        let run = |c: Chain| { let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(c)); let o = play(&mut r, 48000.0, 2.4, |i| pluck(i, 48000.0, 0.22)); assert!(o.iter().all(|f| f[0].is_finite() && f[0].abs() <= 0.941)); 20.0 * rms(&o[38400..]).log10() };
        for amp in [0u8, 3, 5] { let dry = run(Chain { mode: 2, amp, ..Chain::default() }); for k in 0..4 { let mut c = Chain { mode: 2, amp, ..Chain::default() }; *pedal(k, &mut c).0 = true; let l = run(c); println!("amp {amp} pedal {k}: {l:.1} dB, was {dry:.1}"); assert!((l - dry).abs() < 9.0, "pedal {k} changes loudness by {}", l - dry); } }
        let mut all = Chain { mode: 2, amp: 5, gain: 10.0, tr_on: true, tr_depth: 10.0, drive_on: true, drive: 10.0, ..Chain::default() }; for k in 0..4 { let p = pedal(k, &mut all); *p.0 = true; *p.1 = 10.0 } run(all);
    }
    #[test] fn pedals_come_back_on_without_old_sound() {
        for amp in [0u8, 5] { for k in 0..5 { let set = |on: bool| { let mut c = Chain { mode: 2, amp, ..Chain::default() }; if k == 4 { c.drive_on = on; c.drive = 8.0 } else { *pedal(k, &mut c).0 = on } c };
            let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(set(true))); play(&mut r, 48000.0, 1.0, |i| pluck(i, 48000.0, 0.3)); r.d.handle(Msg::Chain(set(false))); play(&mut r, 48000.0, 5.0, |_| 0.0); r.d.handle(Msg::Chain(set(true))); let o = play(&mut r, 48000.0, 0.5, |_| 0.0); let p = o.iter().fold(0f32, |m, f| m.max(f[0].abs())); assert!(p < 0.003, "amp {amp} pedal {k} lets out {p}") } }
    }
    #[test] fn level_changes_glide() {
        let c = Chain { mode: 2, hg_on: true, hg_level: 2.0, cab_on: false, ..Chain::default() }; let s = |i: usize| 0.2 * (2.0 * PI * ((i as f64 * 100.0 / 48000.0) % 1.0) as f32).sin(); let step = |o: &[Fr]| o.windows(2).fold(0f32, |m, w| m.max((w[1][0] - w[0][0]).abs()));
        let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(Chain { hg_level: 6.0, ..c })); let loud = step(&play(&mut r, 48000.0, 1.0, s)[24000..]); r.d.handle(Msg::Chain(c)); play(&mut r, 48000.0, 1.0, s); r.d.handle(Msg::Chain(Chain { hg_level: 6.0, ..c })); let jump = step(&play(&mut r, 48000.0, 0.1, s)); assert!(jump < loud * 1.4, "jump {jump}, normal {loud}");
    }
    #[test] fn tremolo_pulses_at_its_rate_and_stops_cleanly() {
        let c = Chain { mode: 1, tr_on: true, tr_rate: 4.0, tr_depth: 10.0, ..Chain::default() }; let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Chain(c)); let s = |i: usize| 0.2 * (2.0 * PI * ((i as f64 * 440.0 / 48000.0) % 1.0) as f32).sin(); let o = play(&mut r, 48000.0, 3.0, s);
        let e: Vec<bool> = o[48000..144000].chunks(480).map(|c| rms(c) > 0.08).collect(); let ups = e.windows(2).filter(|w| !w[0] && w[1]).count(); assert!((7..=9).contains(&ups), "{ups} pulses in 2 s");
        r.d.handle(Msg::Chain(Chain { tr_on: false, ..c })); let o = play(&mut r, 48000.0, 1.0, s); assert!(o[24000..].chunks(480).all(|c| (rms(c) - 0.1414).abs() < 0.01));
    }
    #[test] fn metronome_keeps_time_and_mute_works() {
        let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Metro { on: true, bpm: 120.0, beats: 4, vol: 0.5 }); let o = play(&mut r, 48000.0, 10.0, |_| 0.0); assert_eq!(r.sh.beat.load(Relaxed), 20); assert!(rms(&o) > 0.005);
        r.d.handle(Msg::Mute(true)); play(&mut r, 48000.0, 0.3, |_| 0.0); assert!(rms(&play(&mut r, 48000.0, 1.0, |_| 0.0)) < 1e-5);
    }
    #[test] fn cpu_headroom() {
        let mut c = crate::settings::factory().into_iter().find(|p| p.name == "Singing sustain").unwrap().chain; c.cab = 6; c.chorus_on = true; c.eq_on = true; c.comp_on = true; let mut r = rig(48000.0, 48000.0); r.d.handle(Msg::Ir(Some(Box::new(Fir::new(&vec![0.001; 2048]))))); r.d.handle(Msg::Chain(c));
        let t = std::time::Instant::now(); play(&mut r, 48000.0, 10.0, |i| pluck(i, 48000.0, 0.2)); let load = t.elapsed().as_secs_f32() / 10.0; println!("full chain uses {:.1}% of one core", load * 100.0); assert!(load < 0.35);
    }
}
