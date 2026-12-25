//! Talks to the AMP-SIM over USB-MIDI. It can identify, read, set the preset volume, change one setting of the current sound, save a preset to a slot and switch to a slot. Nothing else can be built or sent: there is no erase, firmware or factory-reset message here.
use serde::Serialize;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;

const VOL: u32 = 0x1000_0000;
const GLOBALS: u32 = 0x2000_0000;
const COMMIT: u32 = 0xF000_0000;
const SELECT: u32 = 0xE000_0000;
pub const SLOTS: u8 = 80;
pub const SIZE: usize = 92;
/// A preset as the amp sim stores it: volume, effect order, on/off flags, then settings.
pub type Raw = [u8; SIZE];
/// Refuses anything that doesn't look like a preset, so a bad read can never be written back.
pub fn valid(b: &[u8]) -> Option<Raw> { let r: Raw = b.try_into().ok()?; let mut o = r[2..8].to_vec(); o.sort(); (u16::from_le_bytes([r[0], r[1]]) <= 100 && o == [0, 1, 2, 3, 4, 5] && r[8..14].iter().all(|x| *x < 2)).then_some(r) }
#[derive(Clone, Copy, Debug)] enum Req { Identify, Read { kind: u8, addr: u32, len: u32 }, SetVolume(u16), WriteSlot(u8, Raw), Commit, Select(u8), /** One on/off flag or type (1 byte), or one knob (2 bytes), of the current sound */ Live(u8, u8) }

/// The single changes that turn one current sound into another. The effect order can't be changed this way, so that shows up as a mismatch.
fn edits(from: &Raw, to: &Raw) -> Vec<Req> { let mut v = vec![]; for i in (14..20).chain((20..SIZE).step_by(2)).chain(8..14) { if from[i] != to[i] { v.push(Req::Live(i as u8, to[i])) } } if from[..2] != to[..2] { v.push(Req::SetVolume(u16::from_le_bytes([to[0], to[1]]))) } v }
fn ck(b: &[u8]) -> u8 { !b.iter().fold(0u8, |a, x| a.wrapping_add(*x)) }
fn frame(r: Req) -> Vec<u8> {
    let head = |kind: u8, addr: u32, len: u32| { let mut p = vec![kind]; p.extend(addr.to_le_bytes()); p.extend(&len.to_le_bytes()[..3]); p };
    let (cmd, p) = match r { Req::Identify => (0x11, vec![]), Req::Read { kind, addr, len } => (0x23, head(kind, addr, len)), Req::SetVolume(v) => { let mut p = head(4, VOL, 2); p.extend(v.min(100).to_le_bytes()); (0x22, p) }
        Req::WriteSlot(s, d) => { let mut p = head(4, s.min(SLOTS - 1) as u32 * SIZE as u32, SIZE as u32); p.extend(d); (0x22, p) } Req::Commit => (0x22, head(4, COMMIT, 0)), Req::Select(s) => { let mut p = head(4, SELECT + s.min(SLOTS - 1) as u32, 1); p.push(0); (0x22, p) }
        Req::Live(i, v) => { let i = i.clamp(8, SIZE as u8 - 2); let mut p = if i < 20 { head(4, VOL + i as u32, 1) } else { head(4, VOL + (i & !1) as u32, 2) }; p.push(if i < 14 { v.min(1) } else if i < 20 { v } else { v.min(100) }); if i >= 20 { p.push(0) } (0x22, p) } };
    let mut f = vec![0, 0x59, cmd]; f.extend(&(p.len() as u32).to_le_bytes()[..3]); f.extend(&p); f.push(ck(&p)); f
}
fn enc(b: &[u8]) -> Vec<u8> { let mut o = vec![0xF0]; let (mut a, mut n) = (0u32, 0); for x in b { a |= (*x as u32) << n; n += 8; while n >= 7 { o.push((a & 127) as u8); a >>= 7; n -= 7 } } if n > 0 { o.push((a & 127) as u8) } o.push(0xF7); o }
fn dec(s: &[u8]) -> Vec<u8> { let mut o = vec![]; let (mut a, mut n) = (0u32, 0); for x in s { if *x == 0xF0 { continue } if *x == 0xF7 { break } a |= (*x as u32) << n; n += 7; if n >= 8 { o.push(a as u8); a >>= 8; n -= 8 } } o }
fn parse(b: &[u8]) -> Result<(u8, Vec<u8>), String> {
    if b.len() < 7 || b[..2] != [0, 0x59] { return Err("unexpected reply".into()) } let n = u32::from_le_bytes([b[3], b[4], b[5], 0]) as usize;
    if b.len() < n + 7 || ck(&b[6..6 + n]) != b[6 + n] { return Err("damaged reply".into()) } Ok((b[2], b[6..6 + n].to_vec()))
}

struct Port { i: HMIDIIN, o: HMIDIOUT, bufs: Vec<(Box<MIDIHDR>, Box<[u8; 4096]>)>, k: usize }
const HS: u32 = std::mem::size_of::<MIDIHDR>() as u32;
fn is_port(n: &[u16]) -> bool { let e = n.iter().position(|c| *c == 0).unwrap_or(n.len()); String::from_utf16_lossy(&n[..e]).to_lowercase().contains("usb-midi") }
fn find() -> Option<(u32, u32)> { unsafe {
    let a: Vec<u32> = (0..midiInGetNumDevs()).filter(|i| { let mut c = MIDIINCAPSW::default(); midiInGetDevCapsW(*i as usize, &mut c, std::mem::size_of::<MIDIINCAPSW>() as u32) == 0 && { let n = c.szPname; is_port(&n) } }).collect();
    let b: Vec<u32> = (0..midiOutGetNumDevs()).filter(|i| { let mut c = MIDIOUTCAPSW::default(); midiOutGetDevCapsW(*i as usize, &mut c, std::mem::size_of::<MIDIOUTCAPSW>() as u32) == 0 && { let n = c.szPname; is_port(&n) } }).collect();
    if a.len() == 1 && b.len() == 1 { Some((a[0], b[0])) } else { None }
} }
impl Port {
    fn open(ids: (u32, u32)) -> Result<Port, u32> { unsafe {
        let mut i = HMIDIIN::default(); let r = midiInOpen(&mut i, ids.0, None, None, MIDI_WAVE_OPEN_TYPE(0)); if r != 0 { return Err(r) }
        let mut o = HMIDIOUT::default(); let r = midiOutOpen(&mut o, ids.1, None, None, MIDI_WAVE_OPEN_TYPE(0)); if r != 0 { midiInClose(i); return Err(r) }
        let mut p = Port { i, o, bufs: vec![], k: 0 };
        for _ in 0..8 { let mut d = Box::new([0u8; 4096]); let mut h = Box::new(MIDIHDR { lpData: windows::core::PSTR(d.as_mut_ptr()), dwBufferLength: 4096, ..Default::default() }); midiInPrepareHeader(i, &mut *h, HS); midiInAddBuffer(i, &mut *h, HS); p.bufs.push((h, d)) }
        midiInStart(i); Ok(p)
    } }
    fn poll(&mut self) -> Option<Vec<u8>> { unsafe {
        let (h, d) = &mut self.bufs[self.k]; if std::ptr::read_volatile(std::ptr::addr_of!(h.dwFlags)) & MHDR_DONE == 0 { return None }
        let v = d[..h.dwBytesRecorded as usize].to_vec(); h.dwFlags &= !MHDR_DONE; h.dwBytesRecorded = 0; midiInAddBuffer(self.i, &mut **h, HS); self.k = (self.k + 1) % self.bufs.len(); Some(v)
    } }
    fn ask(&mut self, r: Req) -> Result<(u8, Vec<u8>), String> { unsafe {
        while self.poll().is_some() {}
        let mut m = enc(&frame(r)); let mut h = Box::new(MIDIHDR { lpData: windows::core::PSTR(m.as_mut_ptr()), dwBufferLength: m.len() as u32, dwBytesRecorded: m.len() as u32, ..Default::default() });
        if midiOutPrepareHeader(self.o, &mut *h, HS) != 0 { return Err("the MIDI port closed".into()) }
        let sent = midiOutLongMsg(self.o, &*h, HS); let end = Instant::now() + Duration::from_millis(if matches!(r, Req::Commit) { 4000 } else { 600 }); let mut raw = vec![];
        if sent == 0 { while Instant::now() < end { match self.poll() { Some(v) => { raw.extend(v); if raw.last() == Some(&0xF7) { break } } None => std::thread::sleep(Duration::from_millis(1)) } } }
        while midiOutUnprepareHeader(self.o, &mut *h, HS) == MIDIERR_STILLPLAYING { midiOutReset(self.o); std::thread::sleep(Duration::from_millis(2)); if Instant::now() > end + Duration::from_secs(1) { std::mem::forget(h); std::mem::forget(m); return Err("the MIDI port is stuck".into()) } }
        if sent != 0 { return Err("the MIDI port closed".into()) } if raw.is_empty() { return Err("no reply".into()) } parse(&dec(&raw))
    } }
    fn read(&mut self, kind: u8, addr: u32, len: u32) -> Result<Vec<u8>, String> {
        let (c, p) = self.ask(Req::Read { kind, addr, len })?; let mut want = vec![kind]; want.extend(addr.to_le_bytes()); want.extend(&len.to_le_bytes()[..3]);
        if c != 0x23 || p.len() != 8 + len as usize || p[..8] != want[..] { return Err("mismatched reply".into()) } Ok(p[8..].to_vec())
    }
    fn write(&mut self, r: Req) -> Result<(), String> { let (c, a) = self.ask(r)?; if c != 0 || a.first() != Some(&0) { return Err("the amp refused the change".into()) } Ok(()) }
    fn slot(&mut self, s: u8) -> Result<Raw, String> { if s >= SLOTS { return Err("there is no such slot".into()) } valid(&self.read(4, s as u32 * SIZE as u32, SIZE as u32)?).ok_or("that slot holds something unexpected".into()) }
    /// What the amp sim is playing now, including changes that aren't saved.
    fn current(&mut self) -> Result<Raw, String> { valid(&self.read(4, VOL, SIZE as u32)?).ok_or("the current sound couldn't be read".into()) }
    /// Asks again after a bad reply. Only for reads, and writes that are safe to repeat.
    fn again<T>(&mut self, mut f: impl FnMut(&mut Port) -> Result<T, String>) -> Result<T, String> { let mut r = f(self); for _ in 0..3 { if r.is_ok() { break } std::thread::sleep(Duration::from_millis(60)); r = f(self) } r }
    fn now(&mut self) -> Result<(u8, Raw), String> { let s = self.again(|p| p.read(4, GLOBALS, 4))?[0]; if s >= SLOTS { return Err("it's on a slot Riffline doesn't know".into()) } Ok((s, self.again(|p| p.current())?)) }
    /// Writes one slot, makes it permanent and reads it back. What's playing doesn't change.
    fn store(&mut self, s: u8, d: Raw) -> Result<(), String> {
        self.again(|p| p.slot(s))?; self.write(Req::WriteSlot(s, d))?; self.write(Req::Commit)?; if self.again(|p| p.slot(s))? != d { return Err("the slot didn't read back correctly".into()) } Ok(())
    }
    /// Has the amp sim play a slot, then puts back edits that were never saved, if there were any.
    fn play(&mut self, s: u8, live: Option<Raw>) -> Result<(), String> {
        let d = self.again(|p| p.slot(s))?; self.again(|p| p.write(Req::Select(s)))?; let mut ok = false; let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end { std::thread::sleep(Duration::from_millis(80)); if matches!(self.now(), Ok(n) if n == (s, d)) { ok = true; break } } if !ok { return Err("the amp sim didn't switch slots".into()) }
        live.map_or(Ok(()), |l| self.edit(l))
    }
    /// Changes only the settings that differ in the sound that's playing. Nothing is saved.
    fn edit(&mut self, l: Raw) -> Result<(), String> {
        // Types go first, in case the amp sim resets a block's knobs when its type changes. The second pass catches that.
        for _ in 0..2 { let n = self.again(|p| p.current())?; for r in edits(&n, &l) { self.again(|p| p.write(r))? } if self.again(|p| p.current())? == l { return Ok(()) } }
        Err("its unsaved changes couldn't be put back".into())
    }
    fn volume(&mut self) -> Result<u16, String> { let b = self.read(4, VOL, 2)?; Ok(u16::from_le_bytes([b[0], b[1]])) }
}
impl Drop for Port { fn drop(&mut self) { unsafe { midiInReset(self.i); for (h, _) in &mut self.bufs { midiInUnprepareHeader(self.i, &mut **h, HS); } midiInClose(self.i); midiOutClose(self.o); } } }

#[derive(Clone, Default, PartialEq, Serialize, Debug)] #[serde(rename_all = "camelCase")]
pub struct AmpState { /** off, missing, busy, unknown, ready */ pub state: String, pub name: String, pub volume: u16, pub slot: u8 }
pub enum Cmd { Enable(bool), Volume(u16), /** Read a slot */ Slot(u8, mpsc::Sender<Result<Raw, String>>), /** Which slot is playing, and its sound with any unsaved edits */ Now(mpsc::Sender<Result<(u8, Raw), String>>), Save(u8, Raw, mpsc::Sender<Result<(), String>>), Play(u8, Option<Raw>, mpsc::Sender<Result<(), String>>), Edit(Raw, mpsc::Sender<Result<(), String>>) }
pub struct Amp { tx: mpsc::Sender<Cmd>, pub state: Arc<Mutex<AmpState>> }
impl Amp {
    pub fn send(&self, c: Cmd) { let _ = self.tx.send(c); }
    fn wait<T>(&self, c: impl FnOnce(mpsc::Sender<Result<T, String>>) -> Cmd) -> Result<T, String> { let (t, r) = mpsc::channel(); self.send(c(t)); r.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| Err("it didn't answer in time".into())) }
    pub fn slot(&self, s: u8) -> Result<Raw, String> { self.wait(|t| Cmd::Slot(s, t)) }
    pub fn now(&self) -> Result<(u8, Raw), String> { self.wait(Cmd::Now) }
    pub fn play(&self, s: u8, live: Option<Raw>) -> Result<(), String> { self.wait(|t| Cmd::Play(s, live, t)) }
    pub fn edit(&self, l: Raw) -> Result<(), String> { self.wait(|t| Cmd::Edit(l, t)) }
    /// Closes the MIDI port properly before the app ends, so Windows doesn't leave it half open.
    pub fn close(&self) { self.send(Cmd::Enable(false)); let end = Instant::now() + Duration::from_secs(2); while self.get().state != "off" && Instant::now() < end { std::thread::sleep(Duration::from_millis(20)) } }
    pub fn save(&self, s: u8, d: Raw) -> Result<(), String> { self.wait(|t| Cmd::Save(s, d, t)) }
    pub fn get(&self) -> AmpState { self.state.lock().unwrap().clone() }
    pub fn start(enabled: bool, changed: impl Fn(AmpState) + Send + 'static) -> Amp {
        let (tx, rx) = mpsc::channel(); let state = Arc::new(Mutex::new(AmpState { state: "off".into(), ..Default::default() })); let st = state.clone();
        std::thread::Builder::new().name("amp".into()).spawn(move || {
            let (mut on, mut port, mut want, mut fails, mut retry): (bool, Option<Port>, Option<u16>, u32, Instant) = (enabled, None, None, 0, Instant::now()); let mut cur = AmpState::default(); let mut jobs: Vec<Cmd> = vec![];
            let set = |cur: &mut AmpState, n: AmpState| if *cur != n { *cur = n.clone(); *st.lock().unwrap() = n.clone(); changed(n) };
            loop {
                // Anything still queued here had no amp sim to go to.
                for j in jobs.drain(..) { let e = || "it isn't connected".to_string(); match j { Cmd::Slot(_, t) => { let _ = t.send(Err(e())); } Cmd::Now(t) => { let _ = t.send(Err(e())); } Cmd::Save(_, _, t) | Cmd::Play(_, _, t) | Cmd::Edit(_, t) => { let _ = t.send(Err(e())); } _ => {} } }
                let wait = if port.is_some() { 300 } else { 1000 };
                match rx.recv_timeout(Duration::from_millis(wait)) { Ok(c) => { let mut c = Some(c); while let Some(x) = c { match x { Cmd::Enable(e) => on = e, Cmd::Volume(v) => want = Some(v.min(100)), j => jobs.push(j) } c = rx.try_recv().ok() } } Err(mpsc::RecvTimeoutError::Timeout) => {} Err(_) => return }
                if !on { port = None; want = None; set(&mut cur, AmpState { state: "off".into(), ..Default::default() }); continue }
                if port.is_none() {
                    if Instant::now() < retry { continue } retry = Instant::now() + Duration::from_secs(2);
                    let Some(ids) = find() else { want = None; set(&mut cur, AmpState { state: "missing".into(), ..Default::default() }); continue };
                    match Port::open(ids) {
                        Err(_) => { want = None; set(&mut cur, AmpState { state: "busy".into(), ..Default::default() }); continue }
                        Ok(mut p) => match p.ask(Req::Identify) {
                            Ok((0x11, n)) if n.starts_with(b"AMP-SIM") => { let e = n.iter().position(|c| *c == 0).unwrap_or(n.len()); cur.name = String::from_utf8_lossy(&n[..e]).into(); port = Some(p); fails = 0 }
                            _ => { set(&mut cur, AmpState { state: "unknown".into(), ..Default::default() }); retry = Instant::now() + Duration::from_secs(8); continue }
                        },
                    }
                }
                let p = port.as_mut().unwrap(); let mut n = cur.clone();
                let r = (|| -> Result<(), String> { if let Some(v) = want.take() { p.write(Req::SetVolume(v))? } for j in jobs.drain(..) { match j { Cmd::Slot(s, t) => { let _ = t.send(p.again(|p| p.slot(s))); } Cmd::Now(t) => { let _ = t.send(p.now()); } Cmd::Save(s, d, t) => { let _ = t.send(p.store(s, d)); } Cmd::Play(s, l, t) => { let _ = t.send(p.play(s, l)); } Cmd::Edit(l, t) => { let _ = t.send(p.edit(l)); } _ => {} } } n.volume = p.volume()?; n.slot = p.read(4, GLOBALS, 4)?[0]; Ok(()) })();
                match r { Ok(()) => { fails = 0; n.state = "ready".into(); set(&mut cur, n) } Err(_) => { fails += 1; if fails >= 3 { port = None; set(&mut cur, AmpState { state: "missing".into(), ..Default::default() }) } } }
            }
        }).expect("amp thread"); Amp { tx, state }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // Expected bytes come from exchanges verified on the real device.
    #[test] fn frames_match_the_device() {
        assert_eq!(enc(&frame(Req::Identify)), [0xf0, 0x00, 0x32, 0x45, 0, 0, 0, 0x40, 0x7f, 0xf7]);
        let r = frame(Req::Read { kind: 4, addr: VOL, len: 92 }); assert_eq!(r[..14], [0, 0x59, 0x23, 8, 0, 0, 4, 0, 0, 0, 0x10, 0x5c, 0, 0]); assert_eq!(r[14], ck(&r[6..14]));
        let w = frame(Req::SetVolume(50)); assert_eq!(w.len(), 17); assert_eq!(w[6..16], [4, 0, 0, 0, 0x10, 2, 0, 0, 50, 0]);
    }
    #[test] fn volume_is_capped_and_erase_is_unreachable() { let w = frame(Req::SetVolume(9999)); assert_eq!(w[14..16], [100, 0]); for r in [Req::Identify, Req::Read { kind: 5, addr: 0x8000_0000, len: 280 }, Req::SetVolume(1)] { assert!([0x11, 0x22, 0x23].contains(&frame(r)[2])) } }
    #[test] fn slot_saves_match_the_device() {
        let mut d = [0u8; SIZE]; d[0] = 92; for i in 0..6 { d[2 + i] = i as u8 } assert_eq!(valid(&d), Some(d)); let w = frame(Req::WriteSlot(79, d)); assert_eq!(w.len(), 107); assert_eq!(w[2], 0x22); assert_eq!(w[6..14], [4, 0x64, 0x1c, 0, 0, 92, 0, 0]);
        assert_eq!(frame(Req::Commit)[..14], [0, 0x59, 0x22, 8, 0, 0, 4, 0, 0, 0, 0xf0, 0, 0, 0]); let s = frame(Req::Select(79)); assert_eq!(s.len(), 16); assert_eq!(s[..15], [0, 0x59, 0x22, 9, 0, 0, 4, 79, 0, 0, 0xe0, 1, 0, 0, 0]); assert_eq!(frame(Req::WriteSlot(255, d))[7..11], frame(Req::WriteSlot(79, d))[7..11], "never past the last slot");
        for (i, v) in [(0, 101), (2, 1), (8, 2)] { let mut b = d; b[i] = v; assert!(valid(&b).is_none()) } assert!(valid(&d[..91]).is_none()); assert_eq!(crate::settings::unhex(&crate::settings::hex(&d)).unwrap(), d);
    }
    #[test] fn single_changes_stay_inside_the_current_sound() {
        let mut a = [0u8; SIZE]; for i in 0..6 { a[2 + i] = i as u8 } let mut b = a; b[0] = 70; b[8] = 1; b[15] = 9; b[32] = 55; b[90] = 100; let v: Vec<Vec<u8>> = edits(&a, &b).into_iter().map(frame).collect();
        assert_eq!(v.iter().map(|f| f[7..11].to_vec()).collect::<Vec<_>>(), [[15, 0, 0, 0x10], [32, 0, 0, 0x10], [90, 0, 0, 0x10], [8, 0, 0, 0x10], [0, 0, 0, 0x10]]); assert_eq!(v[0][11..15], [1, 0, 0, 9]); assert_eq!(v[1][11..16], [2, 0, 0, 55, 0]);
        for i in 0..=255u8 { let f = frame(Req::Live(i, 255)); let at = u32::from_le_bytes([f[7], f[8], f[9], f[10]]) - VOL; assert!(f[2] == 0x22 && at >= 8 && at + f[11] as u32 <= SIZE as u32) } assert!(edits(&a, &a).is_empty());
    }
    /// Needs the real amp sim: cargo test --lib on_the_device -- --ignored --nocapture. Uses slot 80 and puts everything back.
    #[test] #[ignore] fn on_the_device() {
        let mut p = Port::open(find().expect("no amp sim")).expect("port in use");
        // Riffline may be sharing the port, so its replies can turn up here. Asking again sorts that out.
        fn again<T>(mut f: impl FnMut() -> Result<T, String>) -> T { let mut e = String::new(); for _ in 0..12 { match f() { Ok(v) => return v, Err(x) => { e = x; std::thread::sleep(Duration::from_millis(110)) } } } panic!("{e}") }
        let all = |p: &mut Port| (0..SLOTS).map(|s| again(|| p.slot(s))).collect::<Vec<_>>();
        let was = again(|| p.current()); let home = again(|| p.read(4, GLOBALS, 4))[0]; let before = all(&mut p); assert!(home < SLOTS); let mut bad = vec![];
        for x in crate::settings::factory() { let d = crate::convert::to_amp(&x.chain, &was); again(|| p.store(79, d)); again(|| p.play(79, None)); let ok = again(|| p.current()) == d; println!("{:<18} {}", x.name, if ok { "stored and playing" } else { "WRONG" }); if !ok { bad.push(x.name) } }
        again(|| p.store(79, before[79]));
        // From the last preset back to the first, one setting at a time, then home with any unsaved edits.
        let x = crate::convert::to_amp(&crate::settings::factory()[14].chain, &was); println!("unsaved edits put back: {:?} ({} settings)", p.play(79, Some(x)), edits(&before[79], &x).len()); println!("back home: {:?}", p.play(home, Some(was)));
        let now = again(|| p.current()); let left: Vec<usize> = (0..SIZE).filter(|i| now[*i] != was[*i]).collect(); println!("back on slot {}, unsaved bytes to restore {left:?}", home + 1);
        assert_eq!(all(&mut p), before, "every slot must be as it was"); assert!(bad.is_empty() && left.is_empty(), "{bad:?}"); println!("all 80 slots unchanged");
    }
    #[test] fn packing_round_trips() { for n in 1..300usize { let x: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8).collect(); let e = enc(&x); assert!(e[1..e.len() - 1].iter().all(|b| *b < 128)); assert_eq!(&dec(&e)[..n], &x[..]) } }
    #[test] fn damaged_replies_are_rejected() { let mut f = frame(Req::SetVolume(5)); assert!(parse(&f).is_ok()); f[8] ^= 1; assert!(parse(&f).is_err()); assert!(parse(&[0, 0x59]).is_err()) }
}
