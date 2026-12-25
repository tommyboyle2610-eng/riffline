//! The bridge to Android: sound devices, the amp sim's USB-MIDI port, permissions and the phone's own screens.
//! `Native.kt` is the other half.
use crate::wasapi::Dev;
use jni::{objects::{GlobalRef, JClass, JObject, JString, JValue}, sys::jint, JNIEnv, JavaVM};
use serde::Deserialize;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering::*}, Mutex, OnceLock};
use std::time::{Duration, Instant};

static JAVA: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();
static DIRS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
static MIC: AtomicBool = AtomicBool::new(false);
pub static VISIBLE: AtomicBool = AtomicBool::new(true);
pub static CALL: AtomicBool = AtomicBool::new(false);
/// `key` stays the same when a device comes back. `id` is Android's number for it, which doesn't.
#[derive(Clone, Deserialize)] struct Found { key: String, id: i32, name: String, kind: String, input: bool, first: bool }
static FOUND: Mutex<Vec<Found>> = Mutex::new(vec![]);
fn found() -> Vec<Found> { FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone() }

pub fn files() -> PathBuf { DIRS.get().map(|d| d.0.clone()).unwrap_or_else(|| PathBuf::from(".")) }
pub fn music() -> PathBuf { DIRS.get().map(|d| d.1.clone()).unwrap_or_else(|| files().join("Music")) }
pub fn mic() -> bool { MIC.load(Relaxed) }
pub fn devices(input: bool) -> Vec<Dev> { found().into_iter().filter(|f| f.input == input).map(|f| Dev { id: f.key, name: f.name, is_default: f.first, bluetooth: f.kind == "bt", is_amp: f.kind == "amp", virt: false }).collect() }
pub fn number(key: &str, input: bool) -> Option<i32> { found().into_iter().find(|f| f.key == key && f.input == input).map(|f| f.id) }

/// Asks the Android side to do something and waits for its answer. An answer starting with "!" is an error to show.
pub fn ask(op: &str, arg: &str) -> Result<String, String> {
    let no = |_| "Your phone didn't answer. Close Riffline and open it again.".to_string(); let (vm, class) = JAVA.get().ok_or(()).map_err(no)?; let mut env = vm.attach_current_thread().map_err(|_| ()).map_err(no)?;
    let r = (|| -> jni::errors::Result<String> {
        let (a, b) = (env.new_string(op)?, env.new_string(arg)?); let c: &JClass = class.as_obj().into();
        let o = env.call_static_method(c, "ask", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&a), JValue::Object(&b)])?.l()?; let s = JString::from(o); let s: String = env.get_string(&s)?.into(); Ok(s)
    })();
    if env.exception_check().unwrap_or(false) { let _ = env.exception_clear(); }
    let r = r.map_err(|_| ()).map_err(no)?; match r.strip_prefix('!') { Some(e) => Err(e.into()), None => Ok(r) }
}

fn text(env: &mut JNIEnv, s: &JString) -> String { env.get_string(s).map(|s| s.into()).unwrap_or_default() }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_init(mut env: JNIEnv, class: JClass, files: JString, music: JString) {
    let _ = DIRS.set((text(&mut env, &files).into(), text(&mut env, &music).into())); if let (Ok(vm), Ok(c)) = (env.get_java_vm(), env.new_global_ref(class)) { let _ = JAVA.set((vm, c)); }
}
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_devices(mut env: JNIEnv, _: JClass, json: JString) { if let Ok(v) = serde_json::from_str(&text(&mut env, &json)) { *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = v } }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_mic(_: JNIEnv, _: JClass, on: u8) { if on != 0 && !MIC.swap(true, Relaxed) { crate::allowed() } else if on == 0 { MIC.store(false, Relaxed) } }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_visible(_: JNIEnv, _: JClass, on: u8) { VISIBLE.store(on != 0, Relaxed); crate::seen() }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_call(_: JNIEnv, _: JClass, on: u8) { if CALL.swap(on != 0, Relaxed) != (on != 0) { crate::call() } }
/// Adds up 1 while there's sound to keep going, 2 while recording, 4 while on but waiting, 8 during a phone call.
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_state(_: JNIEnv, _: JClass) -> jint { crate::busy() }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_silence(_: JNIEnv, _: JClass) { crate::silence() }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_quit(_: JNIEnv, _: JClass) { crate::leave() }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_midiOpen(env: JNIEnv, _: JClass, dev: JObject) -> u8 { unsafe { Ports::open(env.get_raw() as _, dev.as_raw() as _) as u8 } }
#[no_mangle] extern "system" fn Java_app_riffline_android_Native_midiClose(_: JNIEnv, _: JClass) { PORTS.lock().unwrap_or_else(|e| e.into_inner()).take(); }

#[link(name = "amidi")] extern "C" {
    fn AMidiDevice_fromJava(env: *mut c_void, dev: *mut c_void, out: *mut *mut c_void) -> i32; fn AMidiDevice_release(d: *mut c_void) -> i32;
    fn AMidiInputPort_open(d: *mut c_void, n: i32, out: *mut *mut c_void) -> i32; fn AMidiInputPort_send(p: *mut c_void, b: *const u8, n: usize) -> isize; fn AMidiInputPort_close(p: *mut c_void);
    fn AMidiOutputPort_open(d: *mut c_void, n: i32, out: *mut *mut c_void) -> i32; fn AMidiOutputPort_receive(p: *mut c_void, op: *mut i32, b: *mut u8, max: usize, n: *mut usize, t: *mut i64) -> isize; fn AMidiOutputPort_close(p: *mut c_void);
}
/// Android names ports from the device's side: what we write to is its input.
struct Ports { dev: *mut c_void, to: *mut c_void, from: *mut c_void, n: u32 }
unsafe impl Send for Ports {}
static PORTS: Mutex<Option<Ports>> = Mutex::new(None);
static COUNT: AtomicU32 = AtomicU32::new(1);
impl Ports {
    unsafe fn open(env: *mut c_void, dev: *mut c_void) -> bool {
        let mut g = PORTS.lock().unwrap_or_else(|e| e.into_inner()); g.take(); let nil = std::ptr::null_mut; let mut p = Ports { dev: nil(), to: nil(), from: nil(), n: COUNT.fetch_add(1, Relaxed) };
        // Dropping `p` closes whatever did open.
        if AMidiDevice_fromJava(env, dev, &mut p.dev) != 0 || AMidiInputPort_open(p.dev, 0, &mut p.to) != 0 || AMidiOutputPort_open(p.dev, 0, &mut p.from) != 0 { return false } *g = Some(p); true
    }
}
/// Only ever dropped on a thread that came from Android, which releasing the device needs.
impl Drop for Ports { fn drop(&mut self) { unsafe { if !self.to.is_null() { AMidiInputPort_close(self.to) } if !self.from.is_null() { AMidiOutputPort_close(self.from) } if !self.dev.is_null() { AMidiDevice_release(self.dev); } } } }

/// The amp sim's control port. It belongs to Android, so this only borrows it for each step.
pub struct Link(u32);
pub fn find() -> Option<u32> { PORTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|p| p.n) }
impl Link {
    pub fn open(n: u32) -> Result<Link, u32> { if find() == Some(n) { Ok(Link(n)) } else { Err(1) } }
    fn with<T>(&self, f: impl FnOnce(&Ports) -> T) -> Result<T, String> { match PORTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { Some(p) if p.n == self.0 => Ok(f(p)), _ => Err("the MIDI port closed".into()) } }
    fn poll(&self) -> Result<Option<Vec<u8>>, String> {
        let (mut b, mut n, mut op, mut t) = ([0u8; 2048], 0usize, 0i32, 0i64); let r = self.with(|p| unsafe { AMidiOutputPort_receive(p.from, &mut op, b.as_mut_ptr(), b.len(), &mut n, &mut t) })?;
        if r < 0 { return Err("the MIDI port closed".into()) } if r == 0 { return Ok(None) } Ok(Some(if op == 1 { b[..n.min(b.len())].to_vec() } else { vec![] }))
    }
    /// Sends one message and collects the reply to it.
    pub fn swap(&mut self, m: Vec<u8>) -> Result<Vec<u8>, String> {
        while self.poll()?.is_some() {} if self.with(|p| unsafe { AMidiInputPort_send(p.to, m.as_ptr(), m.len()) })? != m.len() as isize { return Err("the MIDI port closed".into()) }
        let end = Instant::now() + Duration::from_millis(600); let mut raw = vec![]; while Instant::now() < end { match self.poll()? { Some(v) => { raw.extend(v); if raw.last() == Some(&0xF7) { break } } None => std::thread::sleep(Duration::from_millis(1)) } } Ok(raw)
    }
}
