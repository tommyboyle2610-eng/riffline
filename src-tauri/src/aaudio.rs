//! Android's sound streams (AAudio). It offers the same functions as `wasapi`, so the engine doesn't know which one it's using.
use crate::dsp::Dsp;
use crate::phone;
use crate::resample::Fr;
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;
use std::ffi::{c_char, c_void, CStr};
use std::sync::{atomic::{AtomicBool, AtomicI32, Ordering::*}, Arc};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize)] #[serde(rename_all = "camelCase")]
pub struct Dev { pub id: String, pub name: String, pub is_default: bool, pub bluetooth: bool, pub is_amp: bool, pub virt: bool }
#[derive(Clone, Debug, Serialize, Default)] #[serde(rename_all = "camelCase")]
pub struct Info { pub rate: u32, pub channels: u16, pub period: u32, pub buffer: u32, pub low: bool }

pub fn list(input: bool) -> Result<Vec<Dev>, String> { Ok(phone::devices(input)) }

type Raw = *mut c_void;
type DataCb = unsafe extern "C" fn(Raw, *mut c_void, *mut c_void, i32) -> i32;
type ErrCb = unsafe extern "C" fn(Raw, *mut c_void, i32);
#[link(name = "aaudio")] extern "C" {
    fn AAudio_createStreamBuilder(b: *mut Raw) -> i32; fn AAudio_convertResultToText(r: i32) -> *const c_char;
    fn AAudioStreamBuilder_setDeviceId(b: Raw, v: i32); fn AAudioStreamBuilder_setDirection(b: Raw, v: i32); fn AAudioStreamBuilder_setSharingMode(b: Raw, v: i32); fn AAudioStreamBuilder_setPerformanceMode(b: Raw, v: i32);
    fn AAudioStreamBuilder_setFormat(b: Raw, v: i32); fn AAudioStreamBuilder_setChannelCount(b: Raw, v: i32); fn AAudioStreamBuilder_setUsage(b: Raw, v: i32); fn AAudioStreamBuilder_setContentType(b: Raw, v: i32); fn AAudioStreamBuilder_setInputPreset(b: Raw, v: i32);
    fn AAudioStreamBuilder_setDataCallback(b: Raw, f: DataCb, u: *mut c_void); fn AAudioStreamBuilder_setErrorCallback(b: Raw, f: ErrCb, u: *mut c_void);
    fn AAudioStreamBuilder_openStream(b: Raw, s: *mut Raw) -> i32; fn AAudioStreamBuilder_delete(b: Raw) -> i32;
    fn AAudioStream_requestStart(s: Raw) -> i32; fn AAudioStream_requestStop(s: Raw) -> i32; fn AAudioStream_close(s: Raw) -> i32;
    fn AAudioStream_getFramesPerBurst(s: Raw) -> i32; fn AAudioStream_setBufferSizeInFrames(s: Raw, n: i32) -> i32; fn AAudioStream_getBufferSizeInFrames(s: Raw) -> i32; fn AAudioStream_getBufferCapacityInFrames(s: Raw) -> i32;
    fn AAudioStream_getSampleRate(s: Raw) -> i32; fn AAudioStream_getChannelCount(s: Raw) -> i32; fn AAudioStream_getFormat(s: Raw) -> i32; fn AAudioStream_getPerformanceMode(s: Raw) -> i32; fn AAudioStream_getXRunCount(s: Raw) -> i32;
    fn AAudioStream_getTimestamp(s: Raw, clock: i32, pos: *mut i64, ns: *mut i64) -> i32; fn AAudioStream_getFramesWritten(s: Raw) -> i64;
}
const FLOAT: i32 = 2; const LOW: i32 = 12; const NORMAL: i32 = 10; const EXCLUSIVE: i32 = 0; const SHARED: i32 = 1; const DISCONNECTED: i32 = -899;
/// Sound straight from the socket, without the phone's voice-call clean-up.
const PRESETS: [i32; 2] = [9 /* unprocessed */, 10 /* voice performance */];

fn explain(e: i32) -> String {
    if e == DISCONNECTED { return "The device was unplugged.".into() }
    let t = unsafe { CStr::from_ptr(AAudio_convertResultToText(e)) }.to_string_lossy().trim_start_matches("AAUDIO_ERROR_").to_lowercase().replace('_', " "); format!("Your phone couldn't open the device ({t}).")
}
/// Very quiet sounds are slow to work out unless they're rounded to zero.
fn no_denormals() { #[cfg(target_arch = "aarch64")] unsafe { let mut f: u64; std::arch::asm!("mrs {}, fpcr", out(reg) f); f |= 1 << 24; std::arch::asm!("msr fpcr, {}", in(reg) f) } }

/// What a sound thread works with. `T` is what's handed back when the stream ends.
enum Job { In(Producer<Fr>), Out { dsp: Option<Box<Dsp>>, xruns: i32 } }
struct Ctx { job: Job, ch: usize, burst: i32, cap: i32, stop: AtomicBool, busy: AtomicBool, dead: Arc<AtomicI32> }

unsafe extern "C" fn data(s: Raw, u: *mut c_void, p: *mut c_void, n: i32) -> i32 {
    // Only this thread touches `job` while the stream runs. The flags are atomic, so `end` can watch them.
    let c = u as *mut Ctx; (*c).busy.store(true, SeqCst); if (*c).stop.load(SeqCst) { (*c).busy.store(false, SeqCst); return 1 }
    no_denormals(); let (n, ch) = (n.max(0) as usize, (*c).ch); let p = p as *mut f32;
    match &mut (*c).job {
        Job::In(q) => for i in 0..n { let l = *p.add(i * ch); let f = [l, if ch > 1 { *p.add(i * ch + 1) } else { l }]; let _ = q.push(if f[0].is_finite() && f[1].is_finite() { f } else { [0.0; 2] }); },
        Job::Out { dsp, xruns } => {
            if let Some(d) = dsp { d.process(std::slice::from_raw_parts_mut(p as *mut Fr, n)) }
            // A little more room each time the phone falls behind, and never less.
            let x = AAudioStream_getXRunCount(s); if x > *xruns { *xruns = x; let b = AAudioStream_getBufferSizeInFrames(s) + (*c).burst; if b <= (*c).cap { AAudioStream_setBufferSizeInFrames(s, b); } }
        }
    }
    (*c).busy.store(false, SeqCst); 0
}
unsafe extern "C" fn failed(_: Raw, u: *mut c_void, e: i32) { (*(u as *const Ctx)).dead.store(if e == 0 { DISCONNECTED } else { e }, SeqCst) }

pub struct Stream<T> { raw: Raw, ctx: *mut Ctx, dead: Arc<AtomicI32>, give: fn(Box<Ctx>) -> T, pub info: Info }
// The stream is only ever started and stopped by the engine, which is behind a lock.
unsafe impl<T> Send for Stream<T> {}
impl<T> Stream<T> {
    pub fn finished(&self) -> bool { self.dead.load(SeqCst) != 0 }
    pub fn stop(mut self) -> Option<T> { self.end() }
    fn end(&mut self) -> Option<T> { if self.raw.is_null() { return None } unsafe {
        let c = self.ctx; (*c).stop.store(true, SeqCst); AAudioStream_requestStop(self.raw); std::thread::sleep(Duration::from_millis(12)); AAudioStream_close(self.raw); self.raw = std::ptr::null_mut();
        let t = Instant::now(); while (*c).busy.load(SeqCst) { if t.elapsed() > Duration::from_millis(400) { return None } std::thread::sleep(Duration::from_millis(1)) } // Better to lose a little memory than to free it under a running thread.
        Some((self.give)(Box::from_raw(c)))
    } }
    /// How long after Riffline makes a sound it's heard, as far as the phone can tell. Bluetooth is usually included, but not always all of it.
    pub fn lag(&self) -> Option<f32> { unsafe {
        let (mut p, mut t) = (0i64, 0i64); if self.raw.is_null() || AAudioStream_getTimestamp(self.raw, libc::CLOCK_MONOTONIC, &mut p, &mut t) != 0 { return None }
        let mut n: libc::timespec = std::mem::zeroed(); libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut n); let now = n.tv_sec as i64 * 1_000_000_000 + n.tv_nsec as i64;
        let ms = (AAudioStream_getFramesWritten(self.raw) - p) as f64 * 1000.0 / self.info.rate as f64 - (now - t) as f64 / 1e6; (0.0..2000.0).contains(&ms).then_some(ms as f32)
    } }
}
impl<T> Drop for Stream<T> { fn drop(&mut self) { let _ = self.end(); } }

/// Opens a stream, trying the quickest way first. The job comes back if nothing worked.
unsafe fn open<T>(id: i32, input: bool, low: bool, job: Job, give: fn(Box<Ctx>) -> T) -> Result<Stream<T>, (i32, Job)> {
    let dead = Arc::new(AtomicI32::new(0)); let ctx = Box::into_raw(Box::new(Ctx { job, ch: 2, burst: 0, cap: 0, stop: AtomicBool::new(false), busy: AtomicBool::new(false), dead: dead.clone() }));
    let mut ways = vec![]; for perf in if low { vec![LOW, NORMAL] } else { vec![NORMAL] } { for share in if perf == LOW { vec![EXCLUSIVE, SHARED] } else { vec![SHARED] } { for k in 0..if input { PRESETS.len() } else { 1 } { ways.push((perf, share, k)) } } }
    let mut last = -896;
    for (perf, share, k) in ways {
        let mut b = std::ptr::null_mut(); let r = AAudio_createStreamBuilder(&mut b); if r != 0 { last = r; break }
        AAudioStreamBuilder_setDeviceId(b, id); AAudioStreamBuilder_setDirection(b, input as i32); AAudioStreamBuilder_setSharingMode(b, share); AAudioStreamBuilder_setPerformanceMode(b, perf); AAudioStreamBuilder_setFormat(b, FLOAT);
        if input { AAudioStreamBuilder_setInputPreset(b, PRESETS[k]) } else { AAudioStreamBuilder_setChannelCount(b, 2); AAudioStreamBuilder_setUsage(b, 1); AAudioStreamBuilder_setContentType(b, 2) }
        AAudioStreamBuilder_setDataCallback(b, data, ctx as _); AAudioStreamBuilder_setErrorCallback(b, failed, ctx as _);
        let mut s = std::ptr::null_mut(); let r = AAudioStreamBuilder_openStream(b, &mut s); AAudioStreamBuilder_delete(b); if r != 0 { last = r; continue }
        let (rate, ch, burst, cap) = (AAudioStream_getSampleRate(s), AAudioStream_getChannelCount(s), AAudioStream_getFramesPerBurst(s).max(1), AAudioStream_getBufferCapacityInFrames(s));
        if AAudioStream_getFormat(s) != FLOAT || rate < 8000 || ch < 1 || !input && ch != 2 { AAudioStream_close(s); last = -883; continue }
        (*ctx).ch = ch as usize; (*ctx).burst = burst; (*ctx).cap = cap; if !input { AAudioStream_setBufferSizeInFrames(s, (burst * 2).min(cap)); }
        let info = Info { rate: rate as u32, channels: ch as u16, period: burst as u32, buffer: cap as u32, low: AAudioStream_getPerformanceMode(s) == LOW }; return Ok(Stream { raw: s, ctx, dead, give, info })
    }
    Err((last, Box::from_raw(ctx).job))
}
fn start<T>(s: &Stream<T>) -> Result<(), String> { let r = unsafe { AAudioStream_requestStart(s.raw) }; if r == 0 { Ok(()) } else { Err(explain(r)) } }

/// Returns the running stream plus the queue its samples arrive on. The stream's result is its final error, if any.
pub fn capture(id: String, low: bool) -> Result<(Stream<Option<String>>, Consumer<Fr>), String> {
    if !phone::mic() { return Err("Riffline needs the microphone permission to hear your amp sim. Press the On button to allow it.".into()) }
    let n = phone::number(&id, true).ok_or("The device was unplugged.")?; let (p, c) = RingBuffer::<Fr>::new(48000);
    let s = unsafe { open(n, true, low, Job::In(p), |c: Box<Ctx>| match c.dead.load(SeqCst) { 0 => None, e => Some(explain(e)) }) }.map_err(|e| explain(e.0))?; start(&s)?; Ok((s, c))
}
/// The stream owns the DSP while it runs and hands it back when it ends.
pub fn render(id: String, low: bool, extra_ms: f64, dsp: Box<Dsp>) -> Result<Stream<Box<Dsp>>, (String, Option<Box<Dsp>>)> {
    let Some(n) = phone::number(&id, false) else { return Err(("The device was unplugged.".into(), Some(dsp))) };
    fn dsp_of(j: Job) -> Option<Box<Dsp>> { match j { Job::Out { dsp, .. } => dsp, _ => None } }
    let s = unsafe { open(n, false, low, Job::Out { dsp: Some(dsp), xruns: 0 }, |c: Box<Ctx>| dsp_of(c.job).expect("the output always has a DSP")) }.map_err(|(e, j)| (explain(e), dsp_of(j)))?;
    // Not running yet, so nothing else is using the DSP.
    unsafe { if let Job::Out { dsp: Some(d), .. } = &mut (*s.ctx).job { d.set_rate(s.info.rate as f32, s.info.period as f64, extra_ms) } }
    if let Err(e) = start(&s) { return Err((e, s.stop())) } Ok(s)
}
