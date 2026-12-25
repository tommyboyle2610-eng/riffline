//! Decides what should be running and keeps it running as devices come and go.
use crate::dsp::{Dsp, Edit, Fir, LoopCmd, Msg, Shared, REC};
use crate::recorder::{self, Recording};
use crate::resample::{Fr, InputSrc};
use crate::settings::{self, Settings};
use crate::tuner::{self, Pitch};
use crate::wasapi::{self, Dev, Stream};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;
use std::any::Any;
use std::sync::{atomic::Ordering::Relaxed, Arc};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq, Serialize)] #[serde(rename_all = "camelCase")]
pub struct Status {
    pub inputs: Vec<Dev>, pub outputs: Vec<Dev>, pub input: Option<Dev>, pub output: Option<Dev>, pub live: bool, pub running: bool, pub out_running: bool,
    pub muted: bool, pub volume: f32, pub error: Option<String>, pub latency_ms: f32, pub in_rate: u32, pub out_rate: u32, pub low: bool, pub underruns: u32,
    pub recording: bool, pub metro: bool, pub playing: Option<String>, pub play_secs: f32, pub ir_name: Option<String>, pub tuner: bool, pub feedback_risk: bool, /** Whether Riffline may listen to an input. Always true on a PC, where Windows says so when it opens one. */ pub mic: bool,
    /** Paused for a phone call. */ pub held: bool, /** Headphones went, and the sound comes back when they do. */ pub lost: bool, /** On, but with nothing to play yet. */ pub waiting: bool,
}
#[derive(Clone, Serialize)] #[serde(rename_all = "camelCase")]
pub struct Meter { pub input: f32, pub l: f32, pub r: f32, pub gate: f32, pub limit: f32, pub wave: Vec<f32>, pub loop_state: u32, pub loop_pos: f32, pub loop_secs: f32, pub loop_turn: u32, pub loop_gone: bool, pub beat: u32, pub beat_in_bar: u32, pub rec_secs: f32, pub play_pos: f32, pub pitch: Option<Pitch> }

#[derive(Clone, Debug, PartialEq, Serialize)] pub struct LayerInfo { pub id: usize, pub order: u32, pub rec: bool, pub vol: f32, pub mute: bool, pub speed: f32, pub rev: bool, pub nudge: f32, pub peaks: Vec<f32> }

pub struct Engine {
    pub s: Settings, pub sh: Arc<Shared>, dirty: bool, tx: Producer<Msg>, gc: Consumer<Box<dyn Any + Send>>, vis: Consumer<f32>, tune: Consumer<f32>, tune_buf: Vec<f32>, pitch: Option<Pitch>, pitch_at: Instant,
    parked: Option<Box<Dsp>>, out: Option<(Stream<Box<Dsp>>, Dev)>, inp: Option<(Stream<Option<String>>, Dev)>, inputs: Vec<Dev>, outputs: Vec<Dev>,
    pub live: bool, muted: bool, metro: bool, error: Option<String>, in_retry: Instant, out_retry: Instant, seen_amp: bool, rec: Option<Recording>, playing: Option<(String, f32)>, ir: Option<(Vec<Fr>, u32, String)>, rate: f32, warm_until: Instant, tuning: bool, hidden: bool, closed: bool, held: bool,
    /** How a recording that ended by itself turned out: its name, or what went wrong. */ pub said: Option<Result<String, String>>,
    /** Phone only: the headphones in use, so losing them never moves the guitar to the speaker by itself. */ heard: Option<Dev>, resume: bool,
}
const PHONE: bool = cfg!(target_os = "android");
/// The most spare time, in ms, Riffline will learn to keep for an uneven device. Bluetooth collects sound from a phone in big, uneven helpings.
const MARGIN: f32 = if PHONE { 60.0 } else { 12.0 };
#[cfg(target_os = "android")] fn allowed() -> bool { crate::phone::mic() }
#[cfg(not(target_os = "android"))] fn allowed() -> bool { true }
fn gain(v: f32) -> f32 { let v = v.clamp(0.0, 1.0); v * v }
impl Engine {
    pub fn new(s: Settings) -> Self {
        let sh = Arc::new(Shared::default()); let now = Instant::now(); let mut e = Self::parts(s, sh, now); e.apply_all(); for v in e.s.margins.values_mut() { *v = (*v * 0.8).clamp(0.0, MARGIN) } // one bad session shouldn't add lag for ever
        if let Some(p) = e.s.ir_path.clone() { if e.load_ir(&p).is_err() { e.s.ir_path = None; if e.s.chain.cab == 6 { e.s.chain.cab = 0; e.apply_all() } } } e
    }
    fn make_dsp(sh: &Arc<Shared>) -> (Producer<Msg>, Consumer<Box<dyn Any + Send>>, Consumer<f32>, Consumer<f32>, Box<Dsp>) {
        let (tx, rx) = RingBuffer::new(1024); let (gp, gc) = RingBuffer::new(256); let (vp, vis) = RingBuffer::new(48000); let (tp, tune) = RingBuffer::new(96000); (tx, gc, vis, tune, Box::new(Dsp::new(rx, gp, sh.clone(), vp, tp)))
    }
    fn parts(s: Settings, sh: Arc<Shared>, now: Instant) -> Self {
        let (tx, gc, vis, tune, d) = Self::make_dsp(&sh);
        Engine { s, sh, dirty: false, tx, gc, vis, tune, tune_buf: vec![], pitch: None, pitch_at: now, parked: Some(d), out: None, inp: None, inputs: vec![], outputs: vec![], live: false, muted: false, metro: false, error: None, in_retry: now, out_retry: now, seen_amp: false, rec: None, playing: None, ir: None, rate: 48000.0, warm_until: now, tuning: false, hidden: false, closed: false, held: false, said: None, heard: None, resume: false }
    }
    fn send(&mut self, m: Msg) { if let Some(d) = &mut self.parked { d.handle(m) } else { let _ = self.tx.push(m); } }
    fn apply_all(&mut self) { self.send(Msg::Chain(self.s.chain)); self.send(Msg::LoopVol(self.s.loop_vol)); self.send(Msg::TunerMute(self.s.tuner_mute)); self.send(Msg::Mute(self.muted)); self.send_metro(); self.send_volume(); }
    fn send_metro(&mut self) { let m = Msg::Metro { on: self.metro, bpm: self.s.bpm.clamp(30.0, 300.0), beats: self.s.beats.clamp(1, 12), vol: self.s.metro_vol.clamp(0.0, 1.0) }; self.send(m) }
    fn send_volume(&mut self) { let v = gain(self.volume()); self.send(Msg::Volume(v)) }
    pub fn touch(&mut self) { self.dirty = true }
    fn out_dev(&self) -> Option<Dev> {
        let o = &self.outputs; if let Some(d) = self.s.output_id.as_ref().and_then(|id| o.iter().find(|d| &d.id == id)) { return Some(d.clone()) }
        o.iter().find(|d| d.is_default && !d.is_amp).or_else(|| o.iter().find(|d| !d.is_amp && !d.virt && !d.bluetooth)).or_else(|| o.iter().find(|d| !d.is_amp)).cloned()
    }
    /// Only ever picks the amp sim by itself; an ordinary microphone has to be chosen by hand, which avoids surprise feedback.
    fn in_dev(&self) -> Option<Dev> { self.s.input_id.as_ref().and_then(|id| self.inputs.iter().find(|d| &d.id == id)).or_else(|| self.inputs.iter().find(|d| d.is_amp)).cloned() }
    pub fn volume(&self) -> f32 { self.out_dev().and_then(|d| self.s.out_volumes.get(&d.id).copied()).unwrap_or(0.45) }
    pub fn set_volume(&mut self, v: f32) { if let Some(d) = self.out_dev() { if v.is_finite() { self.s.out_volumes.insert(d.id, v.clamp(0.0, 1.0)); self.dirty = true; self.send_volume() } } }
    pub fn set_mute(&mut self, m: bool) { self.muted = m; self.send(Msg::Mute(m)) }
    pub fn toggle_mute(&mut self) { self.set_mute(!self.muted) }
    pub fn set_chain(&mut self, c: settings::Chain) { self.s.chain = c.sane(); self.dirty = true; self.send(Msg::Chain(self.s.chain)) }
    pub fn set_live(&mut self, l: bool) { if l { self.held = false } /* some apps leave the phone thinking it's in a call, so the player has the last word */ self.live = l; self.heard = None; self.resume = false; self.error = None; self.in_retry = Instant::now(); self.out_retry = self.in_retry; self.reconcile() }
    /// Pauses everything for a phone call. Nothing is switched off, so only what was on comes back.
    pub fn hold(&mut self, on: bool) {
        if on == self.held { return } if on && matches!(self.sh.loop_state.load(Relaxed), 1 | 3) { self.send(Msg::Loop(LoopCmd::Stop)) }
        // Afterwards, the phone needs a moment to give the headphones back.
        self.held = on; self.out_retry = Instant::now() + Duration::from_millis(if on { 0 } else { 700 }); self.in_retry = self.out_retry; self.reconcile()
    }
    /// Everything that makes sound stops.
    pub fn off(&mut self) { self.end_recording(); self.metro = false; self.send_metro(); self.send(Msg::Loop(LoopCmd::Stop)); self.send(Msg::Play(None)); self.playing = None; self.warm_until = Instant::now(); if self.out.is_none() { self.drain() } self.set_live(false) }
    pub fn select(&mut self, input: bool, id: Option<String>) { if input { self.s.input_id = id } else { self.s.output_id = id; self.heard = None; if self.resume { self.resume = false; self.live = true } } self.dirty = true; self.error = None; self.in_retry = Instant::now(); self.out_retry = self.in_retry; self.reconcile() }
    pub fn set_metro(&mut self, on: bool) { self.metro = on; self.send_metro(); self.reconcile() }
    pub fn metro_changed(&mut self) { self.dirty = true; self.send_metro() }
    pub fn looper(&mut self, c: LoopCmd) { if self.held { return } if self.out.is_none() { self.warm_until = Instant::now() + Duration::from_secs(2); self.reconcile() } self.send(Msg::Loop(c)); }
    pub fn layer(&mut self, i: usize, e: Edit) { self.send(Msg::Layer(i, e)) }
    pub fn layers(&self) -> Vec<LayerInfo> {
        let r = |v: f32| (v * 1000.0).round() / 1000.0; let mut v: Vec<_> = self.sh.layers.iter().enumerate().filter(|(_, l)| l.on.load(Relaxed) > 0).map(|(id, l)| LayerInfo { id, order: l.order.load(Relaxed), rec: l.on.load(Relaxed) == 2, vol: r(l.vol.get()), mute: l.mute.load(Relaxed), speed: l.speed.get(), rev: l.rev.load(Relaxed), nudge: r(l.nudge.get()), peaks: l.peaks.0.iter().map(|p| r(p.get())).collect() }).collect(); v.sort_by_key(|l| l.order); v
    }
    pub fn loop_vol(&mut self) { self.dirty = true; let v = self.s.loop_vol.clamp(0.0, 1.0); self.send(Msg::LoopVol(v)) }
    /// The tuner can mute the guitar, so it only runs while its window can be seen.
    pub fn hidden(&mut self, h: bool) { self.hidden = h; self.tuner(self.tuning) }
    fn margin(&mut self, d: &Dev) { let v = self.s.margins.get(&d.id).copied().unwrap_or(if PHONE && d.bluetooth { 10.0 } else if d.virt { 3.0 } else { 0.0 }); self.sh.margin.set(v); self.sh.bump.set(0.0) }
    fn learn(&mut self) { let b = self.sh.bump.get(); if let (true, Some((_, d))) = (b > 0.0, &self.out) { let v = (self.sh.margin.get() + b).min(MARGIN); if self.s.margins.get(&d.id).map_or(true, |o| v > *o + 0.1) { self.s.margins.insert(d.id.clone(), v); self.dirty = true } } }
    pub fn tuner(&mut self, on: bool) { self.tuning = on; let on = on && !self.hidden; self.sh.tuner.store(on, Relaxed); self.tune_buf.clear(); self.pitch = None; }
    pub fn tuner_mute(&mut self) { self.dirty = true; let m = self.s.tuner_mute; self.send(Msg::TunerMute(m)) }
    pub fn restart(&mut self) { self.stop_in(); self.stop_out(); self.out_retry = Instant::now(); self.in_retry = self.out_retry; self.reconcile() }

    pub fn load_ir(&mut self, path: &str) -> Result<(), String> {
        let p = std::path::Path::new(path); let (raw, sr) = recorder::load_ir(p)?; let name = p.file_stem().map(|s| s.to_string_lossy().into()).unwrap_or_default(); self.ir = Some((raw, sr, name)); self.s.ir_path = Some(path.into()); self.dirty = true; self.send_ir(); Ok(())
    }
    fn send_ir(&mut self) { if let Some((raw, sr, _)) = &self.ir { let f = Box::new(Fir::new(&recorder::ir_taps(raw, *sr, self.rate))); self.send(Msg::Ir(Some(f))) } }
    pub fn record(&mut self, on: bool) -> Result<Option<String>, String> {
        if on == self.rec.is_some() { return Ok(None) }
        if on { if self.out.is_none() || self.inp.is_none() { return Err("Turn Riffline on first, then record.".into()) } let (r, p) = recorder::start(self.rate as u32)?; self.rec = Some(r); self.send(Msg::Rec(Some(p))); Ok(None) }
        else { self.send(Msg::Rec(None)); std::thread::sleep(Duration::from_millis(60)); self.collect(); let r = self.rec.take().unwrap(); r.finish().map(|p| Some(p.file_stem().unwrap_or_default().to_string_lossy().into())) }
    }
    pub fn recording(&self) -> bool { self.rec.is_some() }
    pub fn play(&mut self, path: Option<String>) -> Result<(), String> {
        let Some(p) = path else { self.send(Msg::Play(None)); self.playing = None; return Ok(()) }; if self.held { return Err("Riffline is paused for your call. Try again afterwards.".into()) }
        self.warm_until = Instant::now() + Duration::from_secs(1); self.reconcile(); if self.out.is_none() { return Err(self.error.clone().unwrap_or("No output is available.".into())) }
        let (secs, c) = recorder::play(std::path::Path::new(&p), self.rate as u32)?; self.sh.play_ended.store(false, Relaxed); self.send(Msg::Play(Some(c))); self.playing = Some((p, secs)); Ok(())
    }
    /// Whether this file is being written right now.
    pub fn recording_to(&self, p: &str) -> bool { let n = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()); self.rec.as_ref().is_some_and(|r| n(&r.path) == n(p.as_ref())) }
    fn collect(&mut self) { while self.gc.pop().is_ok() {} }
    fn stop_in(&mut self) { if let Some((s, _)) = self.inp.take() { self.send(Msg::Input(None)); s.stop(); } }
    fn stop_out(&mut self) {
        if let Some((s, _)) = self.out.take() { match s.stop() { Some(d) => { self.parked = Some(d); self.drain() } None => self.replace_dsp() } }
        self.end_recording();
    }
    /// Finishes a recording nobody pressed stop on, and remembers to say so.
    fn end_recording(&mut self) { if self.rec.is_some() { self.said = match self.record(false) { Ok(n) => n.map(Ok), Err(e) => Some(Err(e)) } } }
    fn drain(&mut self) { if let Some(d) = &mut self.parked { d.process(&mut []) } }
    /// Only reached if the audio thread crashed; start again from saved settings.
    fn replace_dsp(&mut self) { let (tx, gc, vis, tune, d) = Self::make_dsp(&self.sh); self.tx = tx; self.gc = gc; self.vis = vis; self.tune = tune; self.parked = Some(d); self.rate = 48000.0; self.stop_in(); self.apply_all(); self.send_ir() }

    pub fn refresh(&mut self) { match (wasapi::list(true), wasapi::list(false)) { (Ok(i), Ok(o)) => { self.inputs = i; self.outputs = o } (Err(e), _) | (_, Err(e)) => self.error = Some(e) } }
    pub fn tick(&mut self) {
        self.refresh(); let amp = self.inputs.iter().any(|d| d.is_amp); if amp && !self.seen_amp && self.s.auto_connect && !self.resume { self.live = true; self.in_retry = Instant::now() } self.seen_amp = amp;
        if self.sh.play_ended.load(Relaxed) { self.playing = None } if self.rec.as_ref().map_or(false, |r| r.ended()) { self.end_recording() }
        self.learn(); self.reconcile(); self.collect(); if self.dirty { if let Err(e) = settings::save(&self.s) { self.error = Some(e) } self.dirty = false }
    }
    /// Like other music apps, everything stops when headphones disconnect. It carries on if they come back.
    fn keep_private(&mut self) {
        let speaker = |d: &Dev| d.id.starts_with("speaker:"); let Some(h) = self.heard.clone() else { return }; if speaker(&h) { return }
        if self.outputs.iter().any(|d| d.id == h.id) || (self.resume && self.out_dev().is_some_and(|d| !speaker(&d))) { if self.resume { self.resume = false; self.live = true; self.error = None } return }
        if self.outputs.is_empty() || !self.out_dev().is_some_and(|d| speaker(&d)) || self.resume { return }
        self.resume = self.live; let kept = self.rec.is_some(); self.stop_in(); self.stop_out(); let kept = kept && matches!(self.said, Some(Ok(_))); self.live = false; self.metro = false; self.send_metro(); self.send(Msg::Loop(LoopCmd::Stop)); self.send(Msg::Play(None)); self.playing = None; self.drain(); self.warm_until = Instant::now(); if !self.resume { self.heard = None }
        self.error = Some(format!("{} disconnected, so the sound stopped.{}{}", h.name, if kept { " Your recording was saved." } else { "" }, if self.resume { " The sound comes back when they reconnect. To use the speaker now, tap the power button." } else { "" }));
    }
    pub fn reconcile(&mut self) {
        if self.closed { return }
        if self.inp.as_ref().map_or(false, |(s, _)| s.finished()) { let (s, _) = self.inp.take().unwrap(); self.error = s.stop().flatten(); self.send(Msg::Input(None)); self.in_retry = Instant::now() + Duration::from_millis(1200) }
        if self.out.as_ref().map_or(false, |(s, _)| s.finished()) { self.stop_out(); self.out_retry = Instant::now() + Duration::from_millis(800) }
        if PHONE && self.heard.is_none() && !self.resume { self.heard = self.out.as_ref().map(|(_, d)| d.clone()) } // already open when the player turned Riffline on, or picked it again
        if PHONE { self.keep_private() }
        if self.held { self.stop_in(); self.stop_out(); return }
        let want_in = if self.live { self.in_dev() } else { None };
        if self.inp.as_ref().map(|(_, d)| &d.id) != want_in.as_ref().map(|d| &d.id) { self.stop_in() }
        let looping = !matches!(self.sh.loop_state.load(Relaxed), 0 | 4);
        let need = want_in.is_some() || self.metro || looping || self.playing.is_some() || Instant::now() < self.warm_until; let want_out = if need { self.out_dev() } else { None };
        if self.out.as_ref().map(|(_, d)| &d.id) != want_out.as_ref().map(|d| &d.id) { self.stop_out() }
        if let (Some(d), None) = (&want_out, &self.out) { if Instant::now() >= self.out_retry { if self.parked.is_some() { self.send_volume() } /* before any sound comes out, or it starts at the last output's volume */ if let Some(dsp) = self.parked.take() {
            self.margin(d);
            match wasapi::render(d.id.clone(), self.s.low_latency, self.s.extra_buffer.clamp(0.0, 40.0) as f64, dsp) {
                Ok(s) => { let r = s.info.rate as f32; self.out = Some((s, d.clone())); if !self.resume { self.heard = Some(d.clone()) } if PHONE { self.stop_in() } self.error = None; if (r - self.rate).abs() > 0.5 { self.rate = r; self.send_ir(); if self.playing.take().is_some() { self.send(Msg::Play(None)) } } /* a take is prepared for one rate, and would play at the wrong speed */ self.send_volume() }
                Err((e, d)) => { self.error = Some(e); self.out_retry = Instant::now() + Duration::from_secs(3); match d { Some(d) => self.parked = Some(d), None => self.replace_dsp() } }
            }
        } } }
        if let (Some(d), None, true) = (&want_in, &self.inp, self.out.is_some()) { if Instant::now() >= self.in_retry {
            match wasapi::capture(d.id.clone(), self.s.low_latency) {
                Ok((s, c)) => { let mut i = InputSrc::new(c, s.info.rate as f64, s.info.period as f64); i.prepare(self.rate as f64); if PHONE && self.out.as_ref().is_some_and(|(_, o)| o.bluetooth) { i.roomy() } if let Some((_, o)) = &self.out { let o = o.clone(); self.margin(&o) } self.sh.underruns.store(0, Relaxed); self.send(Msg::Input(Some(Box::new(i)))); self.inp = Some((s, d.clone())); self.error = None }
                Err(e) => { self.error = Some(e); self.in_retry = Instant::now() + Duration::from_secs(3) }
            }
        } }
        self.collect();
    }
    pub fn status(&self) -> Status {
        let (i, o) = (self.inp.as_ref(), self.out.as_ref()); let odev = self.out_dev(); let idev = self.in_dev(); let ms = |p: u32, r: u32| p as f32 / r.max(1) as f32 * 1000.0;
        Status { inputs: self.inputs.clone(), outputs: self.outputs.clone(), feedback_risk: odev.as_ref().map_or(false, |d| d.is_amp) || idev.as_ref().map_or(false, |d| !d.is_amp && !d.virt), input: idev, output: odev, live: self.live, running: i.is_some() && o.is_some(), out_running: o.is_some(), muted: self.muted, volume: self.volume(), error: self.error.clone(),
            latency_ms: match (i, o) { (Some((a, _)), Some((b, _))) => (ms(a.info.period, a.info.rate) * 0.5 + self.sh.latency.get() + b.lag().unwrap_or(ms(b.info.period * 2, b.info.rate))).round(), _ => 0.0 },
            in_rate: i.map_or(0, |x| x.0.info.rate), out_rate: o.map_or(0, |x| x.0.info.rate), low: i.map_or(false, |x| x.0.info.low) || o.map_or(false, |x| x.0.info.low), underruns: self.sh.underruns.load(Relaxed),
            recording: self.rec.is_some(), metro: self.metro, playing: self.playing.as_ref().map(|p| p.0.clone()), play_secs: self.playing.as_ref().map_or(0.0, |p| p.1), ir_name: self.ir.as_ref().map(|i| i.2.clone()), tuner: self.sh.tuner.load(Relaxed), mic: allowed(), held: self.held, lost: self.resume, waiting: self.live || self.resume || self.held && (self.metro || self.playing.is_some() || !matches!(self.sh.loop_state.load(Relaxed), 0 | 4)) }
    }
    pub fn meter(&mut self) -> Meter {
        let mut w = vec![]; while let Ok(x) = self.vis.pop() { w.push(x) }
        let wave = if w.is_empty() { vec![] } else { let n = 64.min(w.len()); (0..n).map(|i| { let a = i * w.len() / n; let b = ((i + 1) * w.len() / n).max(a + 1); let m = w[a..b].iter().fold(0f32, |m, x| if x.abs() > m.abs() { *x } else { m }); (m * 1000.0).round() / 1000.0 }).collect() };
        while let Ok(x) = self.tune.pop() { self.tune_buf.push(x) } let l = self.tune_buf.len();
        if self.sh.tuner.load(Relaxed) && l >= tuner::WIN && self.pitch_at.elapsed() > Duration::from_millis(60) { self.pitch = tuner::detect(&self.tune_buf[l - tuner::WIN..], self.rate); self.pitch_at = Instant::now() } if l > tuner::WIN { self.tune_buf.drain(..l - tuner::WIN); }
        let s = &self.sh; let st = s.loop_state.load(Relaxed);
        Meter { input: s.in_peak.take(), l: s.out_l.take(), r: s.out_r.take(), gate: s.gate_open.get(), limit: s.limit.get(), wave, loop_state: st, loop_pos: if st == REC { 0.0 } else { s.loop_pos.get() }, loop_secs: s.loop_secs.get(), loop_turn: s.loop_turn.load(Relaxed), loop_gone: s.loop_gone.load(Relaxed), beat: s.beat.load(Relaxed), beat_in_bar: s.beat_in_bar.load(Relaxed), rec_secs: self.rec.as_ref().map_or(0.0, |r| r.secs()), play_pos: s.play_frames.load(Relaxed) as f32 / self.rate, pitch: self.pitch.clone() }
    }
    pub fn shutdown(&mut self) { let _ = self.record(false); self.closed = true; self.live = false; self.stop_in(); self.stop_out(); let _ = settings::save(&self.s); }
}
