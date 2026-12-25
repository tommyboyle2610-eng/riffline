//! WAV recording, playback and impulse-response loading.
use crate::resample::{offline, Fr, Sinc};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering}, Arc};
use std::time::Duration;

/// Who to name when a file can't be changed.
const OS: &str = if cfg!(windows) { "Windows" } else { "Your phone" };
#[cfg(windows)] fn now() -> [i32; 6] { let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }; [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond].map(|x| x as i32) }
#[cfg(target_os = "android")] fn now() -> [i32; 6] { unsafe { let s = libc::time(std::ptr::null_mut()); let mut t: libc::tm = std::mem::zeroed(); libc::localtime_r(&s, &mut t); [t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec] } }
#[cfg(target_os = "android")] pub fn folder() -> PathBuf { crate::phone::music() }

#[cfg(not(target_os = "android"))] pub fn folder() -> PathBuf { dirs::audio_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Music")).join("Riffline") }
fn new_path() -> PathBuf {
    let t = now(); let base = format!("Riff {:04}-{:02}-{:02} {:02}.{:02}.{:02}", t[0], t[1], t[2], t[3], t[4], t[5]);
    let mut p = folder().join(format!("{base}.wav")); let mut i = 2; while p.exists() { p = folder().join(format!("{base} ({i}).wav")); i += 1 } p
}
/// A WAV file can't hold more than 4 GB, so a recording is finished just before that (about four hours).
const MOST: u32 = 700_000_000;
pub struct Recording { pub path: PathBuf, pub frames: Arc<AtomicU32>, pub rate: u32, done: Arc<AtomicBool>, join: std::thread::JoinHandle<Result<(), String>> }
impl Recording {
    pub fn secs(&self) -> f32 { self.frames.load(Ordering::Relaxed) as f32 / self.rate as f32 }
    /// The writer has stopped by itself: the file is full, or it couldn't be written.
    pub fn ended(&self) -> bool { self.join.is_finished() }
    /// Doesn't wait for the sound to let go of the recording, because a stalled output might never do that.
    pub fn finish(self) -> Result<PathBuf, String> { self.done.store(true, Ordering::Relaxed); self.join.join().map_err(|_| "The recorder stopped unexpectedly.".to_string())??; Ok(self.path) }
}
pub fn start(rate: u32) -> Result<(Recording, Box<Producer<Fr>>), String> {
    std::fs::create_dir_all(folder()).map_err(|e| format!("Couldn't create the recordings folder: {e}"))?; let path = new_path(); start_at(path, rate)
}
pub fn start_at(path: PathBuf, rate: u32) -> Result<(Recording, Box<Producer<Fr>>), String> {
    let e = |e: hound::Error| format!("Couldn't write the recording: {e}");
    let mut w = hound::WavWriter::create(&path, hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int }).map_err(e)?;
    let (p, mut c) = RingBuffer::<Fr>::new(rate as usize * 4); let frames = Arc::new(AtomicU32::new(0)); let f2 = frames.clone(); let done = Arc::new(AtomicBool::new(false)); let d2 = done.clone();
    let join = std::thread::spawn(move || {
        let (mut since, mut all) = (0u32, 0u32);
        loop {
            let gone = c.is_abandoned() || d2.load(Ordering::Relaxed); let mut n = 0;
            while let Ok(f) = c.pop() { for v in f { w.write_sample((v.clamp(-1.0, 1.0) * 8_388_607.0) as i32).map_err(e)? } n += 1 }
            f2.fetch_add(n, Ordering::Relaxed); all += n; since += n; if since > rate * 5 { w.flush().map_err(e)?; since = 0 } // keeps the file valid if the PC loses power
            if gone || all > MOST { break } std::thread::sleep(Duration::from_millis(40));
        }
        w.finalize().map_err(e)
    });
    Ok((Recording { path, frames, rate, done, join }, Box::new(p)))
}

#[derive(Serialize, Clone)] #[serde(rename_all = "camelCase")]
pub struct Item { pub name: String, pub path: String, pub secs: f32, pub modified: u64 }
pub fn list() -> Vec<Item> {
    let mut v: Vec<Item> = std::fs::read_dir(folder()).into_iter().flatten().flatten().filter(|e| e.path().extension().map_or(false, |x| x.eq_ignore_ascii_case("wav"))).filter_map(|e| {
        let r = hound::WavReader::open(e.path()).ok()?; let m = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        Some(Item { name: e.path().file_stem()?.to_string_lossy().into(), path: e.path().to_string_lossy().into(), secs: r.duration() as f32 / r.spec().sample_rate as f32, modified: m })
    }).collect(); v.sort_by(|a, b| b.modified.cmp(&a.modified)); v
}
/// The real path of a recording, refusing anything that isn't a WAV file directly inside `dir`.
fn inside(dir: &Path, path: &Path) -> Result<PathBuf, String> {
    let p = path.canonicalize().map_err(|_| "That recording no longer exists.")?; let ok = dir.canonicalize().is_ok_and(|d| p.parent() == Some(&d)) && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")); if ok { Ok(p) } else { Err("That file isn't in the recordings folder.".into()) }
}
fn rename_in(dir: &Path, path: &Path, name: &str) -> Result<String, String> {
    let p = inside(dir, path)?; let n = name.trim().trim_end_matches('.').trim_end(); let n = if n.to_lowercase().ends_with(".wav") { n[..n.len() - 4].trim_end() } else { n };
    if n.is_empty() { return Err("Give the recording a name.".into()) } if n.chars().count() > 100 { return Err("That name is too long.".into()) }
    if n.chars().any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)) { return Err(r#"Names can't use \ / : * ? " < > or |"#.into()) }
    let stem = n.split('.').next().unwrap_or("").trim_end().to_uppercase(); if cfg!(windows) && (["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit())) { return Err("Windows keeps that name for itself. Pick another.".into()) }
    let old = p.file_stem().unwrap_or_default().to_string_lossy().to_string(); let to = p.with_file_name(format!("{n}.wav")); if n == old { return Ok(n.into()) }
    if to.exists() && !n.eq_ignore_ascii_case(&old) && n.to_lowercase() != old.to_lowercase() { return Err("Another recording already has that name.".into()) }
    std::fs::rename(&p, &to).map_err(|_| format!("{OS} couldn't rename it. Another program may be using it."))?; Ok(n.into())
}
/// The real path of one of the player's recordings.
pub fn real(path: &Path) -> Result<PathBuf, String> { inside(&folder(), path) }
pub fn rename(path: &Path, name: &str) -> Result<String, String> { rename_in(&folder(), path, name) }
/// Moves a recording to the Recycle Bin, so it can still be restored from there. Windows asks first if it would have to delete it for good.
pub fn delete(path: &Path) -> Result<(), String> { bin(&inside(&folder(), path)?) }
#[cfg(target_os = "android")] fn bin(p: &Path) -> Result<(), String> { std::fs::remove_file(p).map_err(|_| format!("{OS} couldn't delete it. Another app may be using it.")) }
#[cfg(windows)] fn bin(p: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt; use windows::{core::PCWSTR, Win32::UI::Shell::*}; let s = p.as_os_str().to_string_lossy().trim_start_matches(r"\\?\").to_string(); let w: Vec<u16> = std::ffi::OsStr::new(&s).encode_wide().chain([0, 0]).collect();
    let mut o = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(w.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING).0 as u16, ..Default::default() };
    let r = unsafe { SHFileOperationW(&mut o) }; if r == 0 && !o.fAnyOperationsAborted.as_bool() && !p.exists() { Ok(()) } else { Err("Windows couldn't delete it. Another program may be using it.".into()) }
}
fn samples(p: &Path) -> Result<(hound::WavSpec, Box<dyn Iterator<Item = f32> + Send>), String> {
    let r = hound::WavReader::open(p).map_err(|e| format!("Couldn't open that WAV file: {e}"))?; let s = r.spec(); if s.channels == 0 || s.sample_rate < 4000 { return Err("That WAV file isn't usable.".into()) }
    let it: Box<dyn Iterator<Item = f32> + Send> = if s.sample_format == hound::SampleFormat::Float { Box::new(r.into_samples::<f32>().map(|x| x.unwrap_or(0.0))) } else { let k = 1.0 / (1u64 << (s.bits_per_sample - 1)) as f32; Box::new(r.into_samples::<i32>().map(move |x| x.unwrap_or(0) as f32 * k)) };
    Ok((s, it))
}
fn frame(it: &mut dyn Iterator<Item = f32>, ch: usize) -> Option<Fr> { let l = it.next()?; let r = if ch > 1 { it.next().unwrap_or(l) } else { l }; for _ in 2..ch { it.next(); } Some([l, r]) }

/// Streams a recording from disk so long files don't fill memory. Stops when the listener is dropped.
pub fn play(path: &Path, out_rate: u32) -> Result<(f32, Box<Consumer<Fr>>), String> {
    let path = path.canonicalize().map_err(|_| "That recording no longer exists.")?; if !folder().canonicalize().map_or(false, |f| path.starts_with(f)) { return Err("That file isn't in the recordings folder.".into()) }
    let secs = hound::WavReader::open(&path).map(|r| r.duration() as f32 / r.spec().sample_rate as f32).unwrap_or(0.0); let (s, mut it) = samples(&path)?; let (mut p, c) = RingBuffer::<Fr>::new(out_rate as usize / 2);
    std::thread::spawn(move || {
        let ch = s.channels as usize; let step = s.sample_rate as f64 / out_rate as f64; let mut k = Sinc::new(s.sample_rate as f64, out_rate as f64); let mut tail = 0;
        loop {
            while k.frac >= 1.0 { match frame(&mut *it, ch) { Some(f) => k.push(f), None => { k.push([0.0; 2]); tail += 1; if tail > 32 { return } } } k.frac -= 1.0 }
            let f = k.get(); k.frac += step; while p.is_full() { if p.is_abandoned() { return } std::thread::sleep(Duration::from_millis(15)) } let _ = p.push(f);
        }
    }); Ok((secs, Box::new(c)))
}
pub fn load_ir(path: &Path) -> Result<(Vec<Fr>, u32), String> {
    let (s, mut it) = samples(path)?; let mut v = vec![]; while let Some(f) = frame(&mut *it, s.channels as usize) { let m = (f[0] + f[1]) * 0.5; v.push([m, m]); if v.len() > s.sample_rate as usize { break } }
    let pk = v.iter().fold(0f32, |m, f| m.max(f[0].abs())); if !(pk > 1e-6) || !pk.is_finite() { return Err("That file is silent, so it can't be used as a cabinet.".into()) }
    let st = v.iter().position(|f| f[0].abs() > pk * 0.01).unwrap_or(0); Ok((v.split_off(st), s.sample_rate))
}
pub fn ir_taps(raw: &[Fr], rate: u32, out: f32) -> Vec<f32> {
    let mut h: Vec<f32> = offline(raw, rate as f64, out as f64).iter().take(2048).map(|f| f[0]).collect(); let n = h.len(); let fd = (n / 8).max(1); for i in 0..fd.min(n) { h[n - 1 - i] *= i as f32 / fd as f32 }
    // Level-match using a guitar-weighted probe, so files of any loudness sit near the built-in cabinets.
    let mut e = 0.0; let mut cnt = 0.0; for f in [110.0f32, 196.0, 330.0, 660.0, 1200.0, 2400.0] { let (mut a, mut b) = (0.0, 0.0); for (i, x) in h.iter().enumerate() { let w = 2.0 * std::f32::consts::PI * f * i as f32 / out; a += x * w.cos(); b += x * w.sin() } e += a * a + b * b; cnt += 1.0 }
    let g = 1.0 / (e / cnt as f32).sqrt().max(1e-6); for x in &mut h { *x *= g } h
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn renaming_is_safe() {
        let d = std::env::temp_dir().join(format!("riffline-rename-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); let a = d.join("Riff 1.wav"); std::fs::write(&a, b"one").unwrap(); std::fs::write(d.join("Taken.wav"), b"two").unwrap(); let out = d.with_extension("wav"); std::fs::write(&out, b"x").unwrap();
        for bad in ["", "  ", "a/b", "..\\x", "what?", "con", "LPT1.take", "taken", "Taken.wav"] { assert!(rename_in(&d, &a, bad).is_err(), "{bad}"); } assert!(rename_in(&d, &out, "ok").is_err(), "outside the folder"); assert_eq!(std::fs::read(d.join("Taken.wav")).unwrap(), b"two");
        assert_eq!(rename_in(&d, &a, " Verse idea.wav ").unwrap(), "Verse idea"); let b = d.join("Verse idea.wav"); assert_eq!(rename_in(&d, &b, "VERSE idea").unwrap(), "VERSE idea"); assert_eq!(std::fs::read(&b).unwrap(), b"one"); assert!(rename_in(&d, &a, "gone").is_err());
        bin(&b.canonicalize().unwrap()).unwrap(); assert!(!b.exists() && d.join("Taken.wav").exists()); std::fs::remove_dir_all(&d).unwrap(); std::fs::remove_file(out).unwrap();
    }
    /// An output that stalls or disappears never lets go of the recording. Stopping must still finish the file.
    #[test] fn finishing_never_waits_for_the_sound() {
        let p = std::env::temp_dir().join(format!("riffline-stall-{}.wav", std::process::id())); let (r, mut tx) = start_at(p.clone(), 48000).unwrap(); for _ in 0..4800 { tx.push([0.1; 2]).unwrap(); }
        let (t, done) = std::sync::mpsc::channel(); std::thread::spawn(move || t.send(r.finish())); done.recv_timeout(Duration::from_secs(3)).expect("stopping froze").unwrap(); drop(tx); assert_eq!(hound::WavReader::open(&p).unwrap().duration(), 4800); std::fs::remove_file(p).unwrap();
    }
    #[test] fn wav_round_trip() {
        let p = std::env::temp_dir().join(format!("riffline-test-{}.wav", std::process::id())); let (r, mut tx) = start_at(p.clone(), 48000).unwrap(); for i in 0..48000 { let v = (i as f32 * 0.05).sin() * 0.5; tx.push([v, -v * 0.5]).unwrap(); } drop(tx); r.finish().unwrap();
        let (s, mut it) = samples(&p).unwrap(); assert_eq!((s.sample_rate, s.channels, s.bits_per_sample), (48000, 2, 24)); let mut n = 0; while let Some(f) = frame(&mut *it, 2) { let v = (n as f32 * 0.05).sin() * 0.5; assert!((f[0] - v).abs() < 1e-5 && (f[1] + v * 0.5).abs() < 1e-5); n += 1 } assert_eq!(n, 48000); drop(it);
        let (raw, sr) = load_ir(&p).unwrap(); let h = ir_taps(&raw, sr, 44100.0); assert!(h.len() == 2048 && h.iter().all(|x| x.is_finite())); std::fs::remove_file(p).unwrap();
    }
}
