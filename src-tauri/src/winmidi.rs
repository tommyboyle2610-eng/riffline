//! The amp sim's control port, through Windows' own MIDI functions.
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;

pub struct Link { i: HMIDIIN, o: HMIDIOUT, bufs: Vec<(Box<MIDIHDR>, Box<[u8; 4096]>)>, k: usize }
const HS: u32 = std::mem::size_of::<MIDIHDR>() as u32;
fn is_port(n: &[u16]) -> bool { let e = n.iter().position(|c| *c == 0).unwrap_or(n.len()); String::from_utf16_lossy(&n[..e]).to_lowercase().contains("usb-midi") }
pub fn find() -> Option<(u32, u32)> { unsafe {
    let a: Vec<u32> = (0..midiInGetNumDevs()).filter(|i| { let mut c = MIDIINCAPSW::default(); midiInGetDevCapsW(*i as usize, &mut c, std::mem::size_of::<MIDIINCAPSW>() as u32) == 0 && { let n = c.szPname; is_port(&n) } }).collect();
    let b: Vec<u32> = (0..midiOutGetNumDevs()).filter(|i| { let mut c = MIDIOUTCAPSW::default(); midiOutGetDevCapsW(*i as usize, &mut c, std::mem::size_of::<MIDIOUTCAPSW>() as u32) == 0 && { let n = c.szPname; is_port(&n) } }).collect();
    if a.len() == 1 && b.len() == 1 { Some((a[0], b[0])) } else { None }
} }
impl Link {
    pub fn open(ids: (u32, u32)) -> Result<Link, u32> { unsafe {
        let mut i = HMIDIIN::default(); let r = midiInOpen(&mut i, ids.0, None, None, MIDI_WAVE_OPEN_TYPE(0)); if r != 0 { return Err(r) }
        let mut o = HMIDIOUT::default(); let r = midiOutOpen(&mut o, ids.1, None, None, MIDI_WAVE_OPEN_TYPE(0)); if r != 0 { midiInClose(i); return Err(r) }
        let mut p = Link { i, o, bufs: vec![], k: 0 };
        for _ in 0..8 { let mut d = Box::new([0u8; 4096]); let mut h = Box::new(MIDIHDR { lpData: windows::core::PSTR(d.as_mut_ptr()), dwBufferLength: 4096, ..Default::default() }); midiInPrepareHeader(i, &mut *h, HS); midiInAddBuffer(i, &mut *h, HS); p.bufs.push((h, d)) }
        midiInStart(i); Ok(p)
    } }
    fn poll(&mut self) -> Option<Vec<u8>> { unsafe {
        let (h, d) = &mut self.bufs[self.k]; if std::ptr::read_volatile(std::ptr::addr_of!(h.dwFlags)) & MHDR_DONE == 0 { return None }
        let v = d[..h.dwBytesRecorded as usize].to_vec(); h.dwFlags &= !MHDR_DONE; h.dwBytesRecorded = 0; midiInAddBuffer(self.i, &mut **h, HS); self.k = (self.k + 1) % self.bufs.len(); Some(v)
    } }
    /// Sends one message and collects the reply to it.
    pub fn swap(&mut self, mut m: Vec<u8>) -> Result<Vec<u8>, String> { unsafe {
        while self.poll().is_some() {}
        let mut h = Box::new(MIDIHDR { lpData: windows::core::PSTR(m.as_mut_ptr()), dwBufferLength: m.len() as u32, dwBytesRecorded: m.len() as u32, ..Default::default() });
        if midiOutPrepareHeader(self.o, &mut *h, HS) != 0 { return Err("the MIDI port closed".into()) }
        let sent = midiOutLongMsg(self.o, &*h, HS); let end = Instant::now() + Duration::from_millis(600); let mut raw = vec![];
        if sent == 0 { while Instant::now() < end { match self.poll() { Some(v) => { raw.extend(v); if raw.last() == Some(&0xF7) { break } } None => std::thread::sleep(Duration::from_millis(1)) } } }
        while midiOutUnprepareHeader(self.o, &mut *h, HS) == MIDIERR_STILLPLAYING { midiOutReset(self.o); std::thread::sleep(Duration::from_millis(2)); if Instant::now() > end + Duration::from_secs(1) { std::mem::forget(h); std::mem::forget(m); return Err("the MIDI port is stuck".into()) } }
        if sent != 0 { return Err("the MIDI port closed".into()) } Ok(raw)
    } }
}
impl Drop for Link { fn drop(&mut self) { unsafe { midiInReset(self.i); for (h, _) in &mut self.bufs { midiInUnprepareHeader(self.i, &mut **h, HS); } midiInClose(self.i); midiOutClose(self.o); } } }
