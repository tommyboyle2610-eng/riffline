//! Shared-mode WASAPI streams, using the small-period engine when the driver offers it.
use crate::dsp::Dsp;
use crate::resample::Fr;
use rtrb::{Consumer, RingBuffer};
use serde::Serialize;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};
use std::thread::JoinHandle;
use windows::core::{Interface, Result as WR, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dev { pub id: String, pub name: String, pub is_default: bool, pub bluetooth: bool, pub is_amp: bool, pub virt: bool }

const DEVPROP: GUID = GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0);
fn com() { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } }
fn enumerator() -> WR<IMMDeviceEnumerator> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } }
unsafe fn dev_id(d: &IMMDevice) -> WR<String> { let p = d.GetId()?; let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); Ok(s) }

/// The amp sim calls itself "USB-Audio", with the hyphen. Ordinary USB headsets are "USB Audio Device", and must never go live by themselves.
pub fn looks_like_amp(name: &str) -> bool { let n = name.to_lowercase(); n.contains("usb-audio)") || n.trim_end() == "usb-audio" || n.replace([' ', '-', '_'], "").contains("ampsim") }

pub fn list(input: bool) -> Result<Vec<Dev>, String> {
    com();
    let run = || -> WR<Vec<Dev>> { unsafe {
        let en = enumerator()?; let flow = if input { eCapture } else { eRender };
        let def = en.GetDefaultAudioEndpoint(flow, eConsole).and_then(|d| dev_id(&d)).unwrap_or_default();
        let c = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?; let mut v = vec![];
        for i in 0..c.GetCount()? {
            let d = c.Item(i)?; let id = dev_id(&d)?; let st = d.OpenPropertyStore(STGM_READ)?;
            let get = |pid| st.GetValue(&PROPERTYKEY { fmtid: DEVPROP, pid }).map(|v| v.to_string()).unwrap_or_default();
            let (name, bus) = (get(14), get(24).to_uppercase()); let l = name.to_lowercase();
            v.push(Dev { is_default: id == def, bluetooth: bus.starts_with("BTH"), is_amp: looks_like_amp(&name),
                virt: bus == "ROOT" || l.contains("virtual") || l.contains("voicemod") || l.contains("steam streaming"), id, name });
        }
        Ok(v)
    } };
    run().map_err(|e| format!("Windows couldn't list audio devices: {}", e.message()))
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Info { pub rate: u32, pub channels: u16, pub period: u32, pub buffer: u32, pub low: bool }

struct Opened { client: IAudioClient, info: Info, event: HANDLE }
impl Drop for Opened { fn drop(&mut self) { unsafe { let _ = self.client.Stop(); let _ = CloseHandle(self.event); } } }

fn explain(e: &windows::core::Error) -> String {
    match e.code().0 as u32 {
        0x8007_0005 => "Windows is blocking microphone access. Turn it on in Settings > Privacy & security > Microphone > Let desktop apps access your microphone.".into(),
        0x8889_000A => "Another program has exclusive use of this device. Close it and try again.".into(),
        0x8889_0004 => "The device was unplugged.".into(),
        _ => format!("Windows couldn't open the device: {} ({:#010x})", e.message(), e.code().0),
    }
}

unsafe fn open(id: &str, low: bool, raw: bool) -> WR<Opened> {
    let dev = enumerator()?.GetDevice(PCWSTR(HSTRING::from(id).as_ptr()))?;
    let activate = || -> WR<IAudioClient> {
        let c: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        if raw { if let Ok(c2) = c.cast::<IAudioClient2>() {
            let p = AudioClientProperties { cbSize: std::mem::size_of::<AudioClientProperties>() as u32, bIsOffload: false.into(), eCategory: AudioCategory_Other, Options: AUDCLNT_STREAMOPTIONS_RAW };
            let _ = c2.SetClientProperties(&p); // Skips voice-call "enhancements" when the driver allows it.
        } }
        Ok(c)
    };
    let mut client = activate()?;
    let fmt = client.GetMixFormat()?; let f = *fmt;
    let float = f.wFormatTag as u32 == WAVE_FORMAT_IEEE_FLOAT || (f.wFormatTag as u32 == WAVE_FORMAT_EXTENSIBLE && { let e = *(fmt as *const WAVEFORMATEXTENSIBLE); let g = e.SubFormat; g == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT });
    let r = (|| -> WR<Opened> {
        if !float || f.wBitsPerSample != 32 { return Err(windows::core::Error::new(AUDCLNT_E_UNSUPPORTED_FORMAT, "Unsupported mix format")) }
        let mut period = 0; let mut is_low = false;
        if low { if let Ok(c3) = client.cast::<IAudioClient3>() {
            let (mut d, mut fu, mut mi, mut ma) = (0, 0, 0, 0);
            if c3.GetSharedModeEnginePeriod(fmt, &mut d, &mut fu, &mut mi, &mut ma).is_ok() && mi > 0 && mi < d {
                if c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, mi, fmt, None).is_ok() { period = mi; is_low = true } else { client = activate()? }
            }
        } }
        if !is_low {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, fmt, None)?;
            let (mut d, mut m) = (0i64, 0i64); client.GetDevicePeriod(Some(&mut d), Some(&mut m))?;
            period = (d as f64 * f.nSamplesPerSec as f64 / 1e7).round() as u32;
        }
        let event = CreateEventW(None, false, false, None)?;
        let o = Opened { info: Info { rate: f.nSamplesPerSec, channels: f.nChannels, period, buffer: client.GetBufferSize()?, low: is_low }, client: client.clone(), event };
        o.client.SetEventHandle(event)?; Ok(o)
    })();
    CoTaskMemFree(Some(fmt as _)); r
}

fn boost() {
    unsafe { let mut i = 0u32; let _ = AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut i); }
    #[allow(deprecated)] unsafe { use std::arch::x86_64::*; _mm_setcsr(_mm_getcsr() | 0x8040) } // flush denormals
}

pub struct Stream<T> { stop: Arc<AtomicBool>, join: Option<JoinHandle<T>>, pub info: Info }
impl<T> Stream<T> {
    pub fn finished(&self) -> bool { self.join.as_ref().map_or(true, |j| j.is_finished()) }
    /// Windows' share is worked out from its buffer sizes instead.
    pub fn lag(&self) -> Option<f32> { None }
    pub fn stop(mut self) -> Option<T> { self.stop.store(true, Ordering::Relaxed); self.join.take().and_then(|j| j.join().ok()) }
}

/// Returns the running stream plus the queue its samples arrive on. The thread's result is its final error, if any.
pub fn capture(id: String, low: bool) -> Result<(Stream<Option<String>>, Consumer<Fr>), String> {
    let stop = Arc::new(AtomicBool::new(false)); let st = stop.clone(); let (tx, rx) = mpsc::channel();
    let join = std::thread::Builder::new().name("capture".into()).spawn(move || -> Option<String> {
        com();
        let (o, cap) = match unsafe { open(&id, low, true).and_then(|o| { let c: IAudioCaptureClient = o.client.GetService()?; o.client.Start()?; Ok((o, c)) }) } {
            Ok(x) => x, Err(e) => { let _ = tx.send(Err(explain(&e))); return None }
        };
        boost();
        let (mut prod, cons) = RingBuffer::<Fr>::new(o.info.rate as usize / 2);
        let ch = o.info.channels as usize; let _ = tx.send(Ok((o.info.clone(), cons)));
        let r = (|| -> WR<()> { unsafe { while !st.load(Ordering::Relaxed) {
            if WaitForSingleObject(o.event, 200) != WAIT_OBJECT_0 { cap.GetNextPacketSize()?; continue }
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let silent = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0; let s = p as *const f32;
                for i in 0..n as usize {
                    let f = if silent { [0.0; 2] } else { let l = *s.add(i * ch); [l, if ch > 1 { *s.add(i * ch + 1) } else { l }] };
                    let _ = prod.push(if f[0].is_finite() && f[1].is_finite() { f } else { [0.0; 2] });
                }
                cap.ReleaseBuffer(n)?;
            }
        } Ok(()) } })();
        r.err().map(|e| explain(&e))
    }).map_err(|e| e.to_string())?;
    match rx.recv() {
        Ok(Ok((info, cons))) => Ok((Stream { stop, join: Some(join), info }, cons)),
        Ok(Err(e)) => { let _ = join.join(); Err(e) }
        Err(_) => Err("The input stopped unexpectedly.".into()),
    }
}

/// The render thread owns the DSP while it runs and hands it back when it ends.
pub fn render(id: String, low: bool, extra_ms: f64, mut dsp: Box<Dsp>) -> Result<Stream<Box<Dsp>>, (String, Option<Box<Dsp>>)> {
    let stop = Arc::new(AtomicBool::new(false)); let st = stop.clone(); let (tx, rx) = mpsc::channel();
    let join = std::thread::Builder::new().name("render".into()).spawn(move || -> Box<Dsp> {
        com();
        let (o, ren) = match unsafe { open(&id, low, false).and_then(|o| { let r: IAudioRenderClient = o.client.GetService()?; Ok((o, r)) }) } {
            Ok(x) => x, Err(e) => { let _ = tx.send(Err(explain(&e))); return dsp }
        };
        let ch = o.info.channels as usize; let want = (o.info.period * 2).min(o.info.buffer);
        dsp.set_rate(o.info.rate as f32, o.info.period as f64, extra_ms);
        let mut buf = vec![[0f32; 2]; o.info.buffer as usize];
        boost();
        let r = (|| -> WR<()> { unsafe {
            let p = ren.GetBuffer(want)?; let _ = p; ren.ReleaseBuffer(want, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
            o.client.Start()?; let _ = tx.send(Ok(o.info.clone()));
            while !st.load(Ordering::Relaxed) {
                if WaitForSingleObject(o.event, 200) != WAIT_OBJECT_0 { o.client.GetCurrentPadding()?; continue }
                let pad = o.client.GetCurrentPadding()?; let n = want.saturating_sub(pad) as usize; if n == 0 { continue }
                let d = ren.GetBuffer(n as u32)? as *mut f32;
                dsp.process(&mut buf[..n]);
                for i in 0..n {
                    if ch == 1 { *d.add(i) = (buf[i][0] + buf[i][1]) * 0.5 } else { *d.add(i * ch) = buf[i][0]; *d.add(i * ch + 1) = buf[i][1]; for c in 2..ch { *d.add(i * ch + c) = 0.0 } }
                }
                ren.ReleaseBuffer(n as u32, 0)?;
            }
            Ok(())
        } })();
        if let Err(e) = r { let _ = tx.send(Err(explain(&e))); }
        dsp
    }).map_err(|e| (e.to_string(), None))?;
    match rx.recv() {
        Ok(Ok(info)) => Ok(Stream { stop, join: Some(join), info }),
        Ok(Err(e)) => Err((e, join.join().ok())),
        Err(_) => Err(("The output stopped unexpectedly.".into(), join.join().ok())),
    }
}

#[cfg(test)] mod tests {
    #[test] fn only_the_amp_sim_goes_live_by_itself() { for y in ["Microphone (USB-Audio)", "Speakers (2- USB-Audio)", "USB-Audio", "Line (AMP-SIM)", "Amp Sim"] { assert!(super::looks_like_amp(y), "{y}") } for n in ["Microphone (USB Audio Device)", "Headphones (2- USB Audio Device)", "Speakers (Realtek USB Audio)", "Microphone (K66)", "Line (USB Audio CODEC)"] { assert!(!super::looks_like_amp(n), "{n}") } }
}
