//! Windowed-sinc resampling. Used live (with drift correction) and for files.
use rtrb::Consumer;
pub type Fr = [f32; 2];
const TAPS: usize = 32;
const PH: usize = 128;

pub struct Sinc { table: Vec<f32>, hist: [Fr; TAPS * 2], pos: usize, pub frac: f64 }
impl Sinc {
    pub fn new(in_rate: f64, out_rate: f64) -> Self {
        let cut = if out_rate < in_rate { out_rate / in_rate * 0.94 } else { 0.97 };
        let mut table = vec![0f32; (PH + 1) * TAPS];
        for p in 0..=PH {
            let mut sum = 0.0;
            let mut row = [0f64; TAPS];
            for (t, r) in row.iter_mut().enumerate() {
                let x = t as f64 - (TAPS as f64 / 2.0 - 1.0) - p as f64 / PH as f64;
                let s = if x.abs() < 1e-9 { cut } else { (std::f64::consts::PI * x * cut).sin() / (std::f64::consts::PI * x) };
                let w = x / (TAPS as f64 / 2.0);
                let win = if w.abs() >= 1.0 { 0.0 } else { 0.42 + 0.5 * (std::f64::consts::PI * w).cos() + 0.08 * (2.0 * std::f64::consts::PI * w).cos() };
                *r = s * win; sum += *r;
            }
            for t in 0..TAPS { table[p * TAPS + t] = (row[t] / sum) as f32 }
        }
        Sinc { table, hist: [[0.0; 2]; TAPS * 2], pos: 0, frac: 0.0 }
    }
    #[inline] pub fn push(&mut self, f: Fr) { self.hist[self.pos] = f; self.hist[self.pos + TAPS] = f; self.pos = (self.pos + 1) % TAPS }
    #[inline] pub fn get(&self) -> Fr {
        let x = self.frac.clamp(0.0, 0.999_999) as f32 * PH as f32; let i = x as usize; let f = x - i as f32;
        let (a, b) = (&self.table[i * TAPS..(i + 1) * TAPS], &self.table[(i + 1) * TAPS..(i + 2) * TAPS]);
        let h = &self.hist[self.pos..self.pos + TAPS];
        let (mut l, mut r) = (0.0, 0.0);
        for t in 0..TAPS { let c = a[t] + (b[t] - a[t]) * f; l += h[t][0] * c; r += h[t][1] * c }
        [l, r]
    }
}

pub fn offline(src: &[Fr], in_rate: f64, out_rate: f64) -> Vec<Fr> {
    if (in_rate - out_rate).abs() < 0.5 { return src.to_vec() }
    let mut s = Sinc::new(in_rate, out_rate); let step = in_rate / out_rate;
    let n = (src.len() as f64 / step) as usize; let mut out = Vec::with_capacity(n);
    let mut i = 0; let at = |i: usize| src.get(i).copied().unwrap_or([0.0; 2]);
    for _ in 0..TAPS / 2 + 1 { s.push(at(i)); i += 1 }
    for _ in 0..n { out.push(s.get()); s.frac += step; while s.frac >= 1.0 { s.push(at(i)); i += 1; s.frac -= 1.0 } }
    out
}

/// Live input: pulls from the capture thread, converts sample rate and follows clock drift.
pub struct InputSrc {
    cons: Consumer<Fr>, sinc: Sinc, made_for: f64, in_rate: f64, step: f64, in_period: f64, base_target: f64, bump: f64,
    avg: f64, ask: f64, room: (f64, f64), primed: bool, fade: f32, pub underruns: u32,
}
impl InputSrc {
    pub fn new(cons: Consumer<Fr>, in_rate: f64, in_period: f64) -> Self {
        InputSrc { cons, sinc: Sinc::new(in_rate, 48000.0), made_for: 48000.0, in_rate, step: 1.0, in_period, base_target: 0.0, bump: 0.0, avg: 0.0, ask: 0.0, room: (0.001, 0.015), primed: false, fade: 0.0, underruns: 0 }
    }
    /// For outputs that take sound in big, uneven helpings, as Bluetooth does on a phone: keep more ready, and get there faster.
    pub fn roomy(&mut self) { self.room = (0.004, 0.06) }
    /// Builds the filter for this output rate. Slow, so call it before handing the input to the audio thread.
    pub fn prepare(&mut self, out_rate: f64) { if (self.made_for - out_rate).abs() > 0.5 { self.sinc = Sinc::new(self.in_rate, out_rate); self.made_for = out_rate } }
    pub fn bump_ms(&self) -> f32 { (self.bump / self.in_rate * 1000.0) as f32 }
    pub fn configure(&mut self, out_rate: f64, out_period: f64, extra_ms: f64) {
        self.prepare(out_rate); self.step = self.in_rate / out_rate;
        self.base_target = out_period * self.step + self.in_period * 0.5 + (0.001 + extra_ms * 0.001) * self.in_rate; self.ask = out_period * self.step; self.primed = false; self.bump = 0.0;
    }
    fn target(&self) -> f64 { self.base_target + self.bump }
    pub fn latency_ms(&self) -> f32 { ((self.target() + self.in_period * 0.5 + TAPS as f64 / 2.0) / self.in_rate * 1000.0) as f32 }
    pub fn ended(&self) -> bool { self.cons.is_abandoned() && self.cons.is_empty() }
    pub fn pull(&mut self, out: &mut [Fr]) {
        let fill = self.cons.slots() as f64;
        // The phone doesn't say how much Bluetooth takes at once, so the biggest helping so far decides how much to keep ready.
        let ask = out.len() as f64 * self.step; if self.room.1 > 0.05 && ask > self.ask { self.base_target += ask - self.ask; self.ask = ask }
        if !self.primed {
            if fill < self.target() + self.in_period * 0.5 { out.fill([0.0; 2]); return }
            self.primed = true; self.fade = 0.0; self.avg = self.target();
        }
        if fill > self.target() + self.in_period * 2.0 + self.in_rate * (0.005 + self.room.1) {
            for _ in 0..(fill - self.target()) as usize { let _ = self.cons.pop(); }
            self.fade = 0.0; self.avg = self.target();
        }
        self.avg += (fill - self.avg) * 0.02;
        let adj = ((self.avg - self.target()) / self.in_rate * 0.5).clamp(-0.003, 0.003);
        let step = self.step * (1.0 + adj); let df = (1.0 / (0.004 * self.in_rate)) as f32;
        for i in 0..out.len() {
            while self.sinc.frac >= 1.0 {
                match self.cons.pop() {
                    Ok(f) => { self.sinc.push(f); self.sinc.frac -= 1.0 }
                    Err(_) => {
                        // Ran dry: go quiet, then restart with a slightly deeper buffer.
                        self.primed = false; self.sinc.frac = 0.0; if self.cons.is_abandoned() { out[i..].fill([0.0; 2]); return } { self.underruns += 1;
                        self.bump = (self.bump + self.in_rate * self.room.0).min(self.in_rate * self.room.1); }
                        out[i..].fill([0.0; 2]); return;
                    }
                }
            }
            let f = self.sinc.get(); self.fade = (self.fade + df).min(1.0);
            out[i] = [f[0] * self.fade, f[1] * self.fade]; self.sinc.frac += step;
        }
    }
}
