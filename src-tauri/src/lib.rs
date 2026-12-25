pub mod amp; pub mod dsp; pub mod engine; pub mod recorder; pub mod resample; pub mod settings; pub mod trail; pub mod gemini; pub mod tuner;
#[cfg(windows)] pub mod update; #[cfg(windows)] pub mod wasapi; #[cfg(windows)] pub mod winmidi;
// On a phone, these stand in for the Windows ones under the same names.
#[cfg(target_os = "android")] #[path = "update_phone.rs"] pub mod update; #[cfg(target_os = "android")] #[path = "aaudio.rs"] pub mod wasapi; #[cfg(target_os = "android")] pub mod phone;
use amp::{Amp, Cmd};
use engine::{Engine, Status};
use serde::Serialize;
use serde_json::Value;
use trail::Trail;
use settings::{Chain, Preset, Settings};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
#[cfg(desktop)] use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}, WindowEvent};
#[cfg(desktop)] use tauri_plugin_autostart::ManagerExt;
#[cfg(desktop)] use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub struct App { eng: Arc<Mutex<Engine>>, amp: Amp, trail: Mutex<Trail>, presets: Mutex<Vec<Preset>>, quitting: AtomicBool, last: Mutex<Status> }
type St<'a> = State<'a, App>;
type R<T> = Result<T, String>;
fn eng(a: &App) -> std::sync::MutexGuard<'_, Engine> { a.eng.lock().unwrap_or_else(|e| e.into_inner()) }
#[derive(Serialize)] #[serde(rename_all = "camelCase")]
struct Boot { lost: Option<String>, phone: bool, update: update::News, version: String, gemini: bool, settings: Settings, status: Status, presets: Vec<Preset>, amp: amp::AmpState, folder: String, layers: Vec<engine::LayerInfo> }
#[derive(Clone, Serialize)] struct Sync { src: String, settings: Settings }

fn push(app: &AppHandle) { let a = app.state::<App>(); let s = eng(&a).status(); let mut l = a.last.lock().unwrap(); if *l != s { *l = s.clone(); drop(l); let _ = app.emit("status", s); } }
fn sync(app: &AppHandle, src: &str) { let s = eng(&app.state::<App>()).s.clone(); let _ = app.emit("settings", Sync { src: src.into(), settings: s }); push(app) }
fn all_presets(a: &App) -> Vec<Preset> { let mut v = settings::factory(); v.extend(a.presets.lock().unwrap().iter().cloned()); v }

#[tauri::command(async)] fn boot(app: AppHandle, a: St) -> Boot { let e = eng(&a); Boot { lost: if cfg!(mobile) { settings::lost() } else { None }, phone: cfg!(mobile), update: update::news(&app), version: app.package_info().version.to_string(), gemini: gemini::key().is_some(), settings: e.s.clone(), status: e.status(), layers: e.layers(), presets: all_presets(&a), amp: a.amp.get(), folder: if cfg!(mobile) { "Music, then Riffline".into() } else { recorder::folder().to_string_lossy().into() } } }
#[tauri::command(async)] fn set_chain(w: WebviewWindow, a: St, chain: Chain, preset: Option<String>) { { let mut e = eng(&a); e.set_chain(chain); e.s.preset = preset; } sync(w.app_handle(), w.label()) }
#[tauri::command(async)] fn set_volume(w: WebviewWindow, a: St, v: f32) { eng(&a).set_volume(v); push(w.app_handle()) }
#[tauri::command(async)] fn set_mute(app: AppHandle, a: St, on: bool) { eng(&a).set_mute(on); push(&app) }
#[tauri::command(async)] fn set_live(app: AppHandle, a: St, on: bool) { #[cfg(mobile)] if on && !phone::mic() { let _ = phone::ask("mic", ""); } eng(&a).set_live(on); push(&app) }
#[tauri::command(async)] fn select_device(app: AppHandle, a: St, input: bool, id: Option<String>) { eng(&a).select(input, id); sync(&app, "rust") }
#[tauri::command(async)] fn set_metro(app: AppHandle, a: St, on: bool) { eng(&a).set_metro(on); push(&app) }
#[tauri::command(async)] fn looper(app: AppHandle, a: St, cmd: String) -> R<()> { let c = match cmd.as_str() { "main" => dsp::LoopCmd::Main, "stop" => dsp::LoopCmd::Stop, "undo" => dsp::LoopCmd::Undo, "restore" => dsp::LoopCmd::Restore, "clear" => dsp::LoopCmd::Clear, _ => return Err("Unknown looper action.".into()) }; eng(&a).looper(c); push(&app); Ok(()) }
#[tauri::command(async)] fn layer(a: St, id: usize, key: String, value: f32) -> R<()> {
    if !value.is_finite() { return Err("That layer setting isn't valid.".into()) } let e = match key.as_str() { "vol" => dsp::Edit::Vol(value), "mute" => dsp::Edit::Mute(value > 0.5), "speed" if [0.5, 1.0, 1.5, 2.0].contains(&value) => dsp::Edit::Speed(value), "rev" => dsp::Edit::Reverse(value > 0.5), "nudge" => dsp::Edit::Nudge(value), "delete" => dsp::Edit::Delete, _ => return Err("Unknown layer action.".into()) }; eng(&a).layer(id, e); Ok(())
}
#[tauri::command(async)] fn set_tuner(app: AppHandle, a: St, on: bool) { eng(&a).tuner(on); push(&app) }
#[tauri::command(async)] fn record(app: AppHandle, a: St, on: bool) -> R<Option<String>> { let r = eng(&a).record(on); push(&app); r }
/// Finished recordings. The one still being made isn't ready to play.
fn takes(a: &App) -> Vec<recorder::Item> { let l = recorder::list(); let e = eng(a); l.into_iter().filter(|i| !e.recording_to(&i.path)).collect() }
#[tauri::command(async)] fn recordings(a: St) -> Vec<recorder::Item> { takes(&a) }
/// Stops a recording that's playing before its file is changed.
fn release(app: &AppHandle, a: &App, path: &str) -> R<()> { let mut e = eng(a); if e.recording_to(path) { return Err("Stop recording first.".into()) } let on = e.status().playing.as_deref() == Some(path); if on { let _ = e.play(None); } drop(e); if on { push(app); std::thread::sleep(Duration::from_millis(60)) } Ok(()) }
#[tauri::command(async)] fn rename_recording(app: AppHandle, a: St, path: String, name: String) -> R<Vec<recorder::Item>> { release(&app, &a, &path)?; recorder::rename(path.as_ref(), &name)?; Ok(takes(&a)) }
#[tauri::command(async)] fn delete_recording(app: AppHandle, a: St, path: String) -> R<Vec<recorder::Item>> { release(&app, &a, &path)?; recorder::delete(path.as_ref())?; Ok(takes(&a)) }
#[tauri::command(async)] fn play(app: AppHandle, a: St, path: Option<String>) -> R<()> { let r = eng(&a).play(path); push(&app); r }
#[cfg(mobile)] #[tauri::command(async)] fn open_folder() -> R<()> { Err("Open the Files app, then Music and Riffline.".into()) }
/// Asks for the microphone, or opens the phone's settings if it has been refused for good.
#[cfg(mobile)] #[tauri::command(async)] fn allow_mic() -> R<()> { phone::ask("mic", "").map(|_| ()) }
#[cfg(desktop)] #[tauri::command(async)] fn allow_mic() {}
/// A small tap from the phone's motor.
#[cfg(mobile)] #[tauri::command(async)] fn buzz(kind: String) { let _ = phone::ask("buzz", &kind); }
#[cfg(desktop)] #[tauri::command(async)] fn buzz(kind: String) { let _ = kind; }
/// Opens the phone's share sheet for one recording.
#[cfg(mobile)] #[tauri::command(async)] fn share_recording(path: String) -> R<()> { phone::ask("share", &recorder::real(path.as_ref())?.to_string_lossy()).map(|_| ()) }
#[cfg(desktop)] #[tauri::command(async)] fn share_recording(path: String) -> R<()> { let _ = path; Err("Use Open folder instead.".into()) }
#[cfg(desktop)] #[tauri::command(async)] fn open_folder() -> R<()> { let f = recorder::folder(); std::fs::create_dir_all(&f).map_err(|e| e.to_string())?; std::process::Command::new("explorer.exe").arg(f).spawn().map(|_| ()).map_err(|e| e.to_string()) }
#[tauri::command(async)] fn pick_ir(app: AppHandle, a: St) -> R<Option<String>> {
    #[cfg(mobile)] let p = { let p = phone::ask("pick", "")?; if p.is_empty() { return Ok(None) } p };
    #[cfg(desktop)] let p = { use tauri_plugin_dialog::DialogExt; let Some(f) = app.dialog().file().add_filter("Cabinet impulse response", &["wav"]).blocking_pick_file() else { return Ok(None) }; f.into_path().map_err(|e| e.to_string())?.to_string_lossy().to_string() };
    { let mut e = eng(&a); e.load_ir(&p)?; let mut c = e.s.chain; c.cab = 6; c.cab_on = true; e.set_chain(c); } sync(&app, "rust"); Ok(Some(p))
}
#[tauri::command(async)] fn amp_volume(a: St, v: u16) { a.amp.send(Cmd::Volume(v)) }
/// Keeps the amp sim in step with the signal path: its own sound for Direct and Effects, switched off under Riffline's amp. Nothing is saved to it.
fn follow(a: &App, mode: u8) -> R<()> {
    let mut t = a.trail.lock().unwrap_or_else(|e| e.into_inner()); let (at, live) = a.amp.now().map_err(|e| format!("The amp sim couldn't be reached: {e}."))?; let m = t.follow(mode, at, live);
    if m.live != live { a.amp.edit(m.live).map_err(|e| format!("The amp sim didn't change over: {e}."))? }
    let old = t.text(); t.moved(&m); let new = t.text(); if new != old { settings::save_trail(new) } Ok(())
}
/// Passes on news of the amp sim. If the player turns it to another slot while Riffline's amp is on, that slot's own amp has to go off too.
fn watch(app: AppHandle) -> impl Fn(amp::AmpState) + Send + 'static {
    let was = Mutex::new(None);
    move |s| {
        let now = (s.state == "ready").then_some(s.slot); let was = std::mem::replace(&mut *was.lock().unwrap_or_else(|e| e.into_inner()), now); let _ = app.emit("amp", s);
        if was.is_some() && now.is_some() && was != now { let app = app.clone(); std::thread::spawn(move || if let Some(a) = app.try_state::<App>() { let on = { let e = eng(&a); e.s.chain.mode == 2 && e.status().input.is_some_and(|d| d.is_amp) }; if on && !a.quitting.load(Ordering::Relaxed) { let _ = follow(&a, 2); } }); }
    }
}
#[tauri::command(async)] fn amp_follow(a: St, mode: u8) -> R<()> { follow(&a, mode) }
#[cfg(mobile)] #[tauri::command(async)] fn update_check(app: AppHandle) { update::check(&app) }
#[cfg(mobile)] #[tauri::command(async)] fn update_install(app: AppHandle) -> R<()> { update::install(&app) }
#[cfg(desktop)] #[tauri::command] async fn update_check(app: AppHandle) { update::check(app).await }
#[cfg(desktop)] #[tauri::command(async)] fn update_install(app: AppHandle, a: St) -> R<()> { if eng(&a).recording() { return Err("Stop recording first, then update.".into()) } update::install(&app, || { a.quitting.store(true, Ordering::Relaxed); eng(&a).shutdown(); let_go(&app) }) }
#[tauri::command(async)] fn gemini_key(key: Option<String>) -> R<bool> { match key { Some(k) => gemini::set_key(&k)?, None => gemini::forget_key() } Ok(gemini::key().is_some()) }
/// With `change`, Gemini adjusts the current sound instead of starting a new one.
#[tauri::command(async)] fn gemini_make(a: St, text: String, change: bool) -> R<gemini::Idea> { let (c, n) = { let e = eng(&a); (e.s.chain, e.s.preset.clone().unwrap_or_else(|| "Current sound".into())) }; gemini::make(&text, change.then_some((n.as_str(), &c))) }
#[cfg(mobile)] #[tauri::command(async)] fn gemini_site() -> R<()> { phone::ask("open", "https://aistudio.google.com/apikey").map(|_| ()) }
#[cfg(desktop)] #[tauri::command] fn gemini_site() { let _ = std::process::Command::new("explorer").arg("https://aistudio.google.com/apikey").spawn(); }
#[tauri::command(async)] fn save_preset(a: St, name: String, amp_volume: Option<u16>) -> R<Vec<Preset>> {
    let name = settings::preset_name(&name)?;
    let c = { let mut e = eng(&a); e.s.preset = Some(name.clone()); e.touch(); e.s.chain }; { let mut p = a.presets.lock().unwrap(); p.retain(|x| !x.name.eq_ignore_ascii_case(&name)); p.push(Preset { name, style: "Yours".into(), chain: c, amp_volume: amp_volume.map(|v| v.min(100)), factory: false }); settings::save_presets(&p)?; } Ok(all_presets(&a))
}
#[tauri::command(async)] fn rename_preset(w: WebviewWindow, a: St, name: String, to: String) -> R<Vec<Preset>> {
    let to = { let mut p = a.presets.lock().unwrap(); let (v, to) = settings::rename_preset(&p, &name, &to)?; settings::save_presets(&v)?; *p = v; to };
    { let mut e = eng(&a); if e.s.preset.as_ref() == Some(&name) { e.s.preset = Some(to); e.touch() } } sync(w.app_handle(), w.label()); Ok(all_presets(&a))
}
#[tauri::command(async)] fn delete_preset(a: St, name: String) -> R<Vec<Preset>> { { let mut p = a.presets.lock().unwrap(); p.retain(|x| x.name != name); settings::save_presets(&p)?; } { let mut e = eng(&a); if e.s.preset.as_ref() == Some(&name) { e.s.preset = None; e.touch() } } Ok(all_presets(&a)) }
#[tauri::command(async)] fn set_option(w: WebviewWindow, a: St, key: String, value: Value) -> R<()> {
    let app = w.app_handle(); let bad = || "That setting isn't valid.".to_string(); let b = || value.as_bool().ok_or_else(bad); let f = |lo: f64, hi: f64| value.as_f64().map(|v| v.clamp(lo, hi) as f32).ok_or_else(bad);
    match key.as_str() {
        "theme" => { let t = value.as_str().filter(|t| ["amp", "studio", "glass"].contains(t)).ok_or_else(bad)?; eng(&a).s.theme = t.into() }
        "onboarded" => eng(&a).s.onboarded = b()?, "autoUpdate" => eng(&a).s.auto_update = b()?, "advanced" => eng(&a).s.advanced = b()?, "autoConnect" => eng(&a).s.auto_connect = b()?, "tray" => { let on = b()?; let mut e = eng(&a); e.s.tray = on; e.s.close_asked = true } "reduceMotion" => eng(&a).s.reduce_motion = b()?,
        #[cfg(desktop)] "mini" => { let on = b()?; eng(&a).s.mini = on; show_mini(app, on) }
        #[cfg(desktop)] "hotkeys" => { let on = b()?; hotkeys(app, on)?; eng(&a).s.hotkeys = on }
        #[cfg(desktop)] "autostart" => { let on = b()?; let l = app.autolaunch(); if on { l.enable().map_err(|e| format!("Windows didn't accept the startup setting: {e}"))? } else if l.is_enabled().unwrap_or(false) { l.disable().map_err(|e| format!("Windows didn't accept the startup setting: {e}"))? } eng(&a).s.autostart = on }
        "ampControl" => { let on = b()?; if !on && a.amp.get().state == "ready" { let _ = follow(&a, 0); } /* its own amp goes back on first */ a.amp.send(Cmd::Enable(on)); eng(&a).s.amp_control = on }
        "steady" => { let on = b()?; let mut e = eng(&a); e.s.low_latency = !on; e.s.extra_buffer = if on { 10.0 } else { 0.0 }; e.restart() }
        "lowLatency" => { let on = b()?; let mut e = eng(&a); e.s.low_latency = on; e.restart() } "extraBuffer" => { let v = f(0.0, 40.0)?; let mut e = eng(&a); e.s.extra_buffer = v; e.restart() }
        "bpm" => { let v = f(30.0, 300.0)?; let mut e = eng(&a); e.s.bpm = v; e.metro_changed() } "beats" => { let v = f(1.0, 12.0)? as u8; let mut e = eng(&a); e.s.beats = v; e.metro_changed() } "metroVol" => { let v = f(0.0, 1.0)?; let mut e = eng(&a); e.s.metro_vol = v; e.metro_changed() }
        "loopVol" => { let v = f(0.0, 1.0)?; let mut e = eng(&a); e.s.loop_vol = v; e.loop_vol() } "tunerMute" => { let v = b()?; let mut e = eng(&a); e.s.tuner_mute = v; e.tuner_mute() }
        _ => return Err(bad()),
    }
    eng(&a).touch(); sync(app, w.label()); Ok(())
}
/// The answer to "keep running?" the first time the window is closed.
#[tauri::command(async)] fn close_choice(w: WebviewWindow, a: St, keep: bool) { { let mut e = eng(&a); e.s.tray = keep; e.s.close_asked = true; e.touch() } if keep { hide_main(w.app_handle()); sync(w.app_handle(), "rust") } else { quit_app(w.app_handle()) } }
#[tauri::command] fn show_main(app: AppHandle) { open_main(&app) }
#[tauri::command] fn quit(app: AppHandle) { quit_app(&app) }
#[cfg(mobile)] #[tauri::command(async)] fn ready() { let _ = phone::ask("ready", ""); }
/// The colour behind the phone's status bar, to match the look.
#[cfg(mobile)] #[tauri::command(async)] fn bars(color: String) { let _ = phone::ask("bars", &color); }
#[cfg(desktop)] #[tauri::command(async)] fn bars(color: String) { let _ = color; }
#[cfg(desktop)] #[tauri::command] fn ready(w: WebviewWindow, a: St) { if w.label() == "main" && (UPDATED.load(Ordering::Relaxed) || !std::env::args().any(|x| x == "--hidden")) { let _ = w.show(); let _ = w.set_focus(); } let mini = eng(&a).s.mini; if w.label() == "mini" && mini { show_mini(w.app_handle(), true) } }

/// The first start after an update, or after one failed. The player is waiting to see Riffline come back, even if Windows had started it hidden.
#[cfg(desktop)] static UPDATED: AtomicBool = AtomicBool::new(false);
/// Whether the interface can be seen, so the tuner and meters rest when it can't.
#[cfg(mobile)] fn hide_main(_: &AppHandle) {}
#[cfg(mobile)] fn open_main(_: &AppHandle) {}
#[cfg(mobile)] fn quit_app(_: &AppHandle) { leave(); let _ = phone::ask("quit", ""); }
#[cfg(mobile)] static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();
#[cfg(mobile)] pub(crate) fn seen() { if let Some(h) = APP.get() { let h = h.clone(); std::thread::spawn(move || { /* the latest, whichever thread gets here first */ eng(&h.state::<App>()).hidden(!phone::VISIBLE.load(Ordering::Relaxed)); push(&h) }); } }
#[cfg(mobile)] pub(crate) fn busy() -> i32 { APP.get().map_or(0, |h| { let s = h.state::<App>().last.lock().unwrap_or_else(|e| e.into_inner()).clone(); (s.out_running || s.running) as i32 | (s.recording as i32) << 1 | (s.waiting as i32) << 2 | (s.held as i32) << 3 }) }
/// A phone call has started or ended.
#[cfg(mobile)] pub(crate) fn call() { if let Some(h) = APP.get() { let h = h.clone(); std::thread::spawn(move || { { let a = h.state::<App>(); let mut e = eng(&a); e.hold(phone::CALL.load(Ordering::Relaxed)) } push(&h) }); } }
/// While Riffline is out of sight and silent, the amp sim has its own sound back. Android may close the app at any time then, without a word.
#[cfg(mobile)] fn rest(h: AppHandle) {
    let (mut idle, mut resting) = (0, false);
    loop {
        std::thread::sleep(Duration::from_secs(1)); idle = if phone::VISIBLE.load(Ordering::Relaxed) || busy() & 3 != 0 { 0 } else { idle + 1 }; let want = idle >= 2; if want == resting { continue }
        let a = h.state::<App>(); if a.quitting.load(Ordering::Relaxed) { return } let on = { let e = eng(&a); e.s.chain.mode == 2 && e.status().input.is_some_and(|d| d.is_amp) };
        if !on { resting = want; continue } if a.amp.get().state != "ready" { continue } if follow(&a, if want { 0 } else { 2 }).is_ok() { resting = want }
    }
}
/// The player has just allowed the microphone, so start listening.
#[cfg(mobile)] pub(crate) fn allowed() { if let Some(h) = APP.get() { let h = h.clone(); std::thread::spawn(move || { eng(&h.state::<App>()).set_live(true); push(&h) }); } }
/// Everything that makes sound stops, from the notification's button.
#[cfg(mobile)] pub(crate) fn silence() { if let Some(h) = APP.get() { let h = h.clone(); std::thread::spawn(move || { { let a = h.state::<App>(); eng(&a).off(); } push(&h) }); } }
/// Saves everything and gives the amp sim its own sound back before Android closes the app. A second caller waits for the first, so nothing ends the app halfway.
#[cfg(mobile)] pub(crate) fn leave() { static ONCE: std::sync::Once = std::sync::Once::new(); ONCE.call_once(|| if let Some(h) = APP.get() { let a = h.state::<App>(); a.quitting.store(true, Ordering::Relaxed); eng(&a).shutdown(); let_go(h) }) }
#[cfg(desktop)] fn hide_main(app: &AppHandle) { if let Some(w) = app.get_webview_window("main") { let _ = w.hide(); } eng(&app.state::<App>()).hidden(true); push(app) }
#[cfg(desktop)] fn open_main(app: &AppHandle) { eng(&app.state::<App>()).hidden(false); if let Some(w) = app.get_webview_window("main") { let _ = w.show(); let _ = w.unminimize(); let _ = w.set_focus(); } }
#[cfg(desktop)] fn show_mini(app: &AppHandle, on: bool) { if let Some(w) = app.get_webview_window("mini") { if on { if let Ok(Some(m)) = app.primary_monitor() { let (s, k) = (m.size(), m.scale_factor()); let _ = w.set_position(tauri::PhysicalPosition::new(s.width as i32 - (364.0 * k) as i32, s.height as i32 - (190.0 * k) as i32)); } let _ = w.show(); } else { let _ = w.hide(); } } }
#[cfg(desktop)] fn quit_app(app: &AppHandle) { let a = app.state::<App>(); a.quitting.store(true, Ordering::Relaxed); eng(&a).shutdown();
    // Give the amp sim its own sound back and let go of it before the app ends.
    let app = app.clone(); std::thread::spawn(move || { let_go(&app); app.exit(0) }); }
fn let_go(app: &AppHandle) { let a = app.state::<App>(); if a.amp.get().state == "ready" { let _ = follow(&a, 0); } a.amp.close() }
#[cfg(desktop)] fn hotkeys(app: &AppHandle, on: bool) -> R<()> {
    let g = app.global_shortcut(); let _ = g.unregister_all(); if !on { return Ok(()) }
    for k in ["ctrl+alt+m", "ctrl+alt+r"] { if g.register(k).is_err() { let _ = g.unregister_all(); return Err(format!("Another program already uses {}.", if k.ends_with('m') { "Ctrl+Alt+M" } else { "Ctrl+Alt+R" })) } } Ok(())
}
#[cfg(desktop)] fn toggle_record(app: &AppHandle) { let a = app.state::<App>(); let r = { let mut e = eng(&a); let on = !e.recording(); e.record(on) }; push(app); match r { Ok(Some(n)) => { let _ = app.emit("saved", n); } Err(e) => { let _ = app.emit("problem", e); } _ => {} } }

#[cfg(mobile)] #[tauri::mobile_entry_point] fn start() { run() }
#[cfg(mobile)] pub fn run() {
    let s = settings::load(); let amp_on = s.amp_control;
    tauri::Builder::default().setup(move |app| {
        let h = app.handle().clone(); let h2 = h.clone(); let amp = Amp::start(amp_on, watch(h2)); app.manage(update::Updates::default());
        let e = Arc::new(Mutex::new(Engine::new(s))); app.manage(App { eng: e.clone(), amp, trail: Mutex::new(Trail::from(&settings::load_trail())), presets: Mutex::new(settings::load_presets()), quitting: AtomicBool::new(false), last: Mutex::new(Status::default()) }); let _ = APP.set(h.clone());
        for c in app.config().app.windows.clone() { tauri::WebviewWindowBuilder::from_config(app.handle(), &c)?.build()?; }
        let h4 = h.clone(); std::thread::spawn(move || rest(h4)); let (e1, h1) = (e.clone(), h.clone()); std::thread::spawn(move || loop { let said = { let mut e = e1.lock().unwrap_or_else(|e| e.into_inner()); e.tick(); e.said.take() }; match said { Some(Ok(n)) => { let _ = h1.emit("saved", n); } Some(Err(e)) => { let _ = h1.emit("problem", e); } None => {} } push(&h1); std::thread::sleep(Duration::from_millis(900)) });
        let (mut seen, h3) = (vec![], h.clone()); std::thread::spawn(move || loop { std::thread::sleep(Duration::from_millis(33)); let (m, ly) = { let mut g = e.lock().unwrap_or_else(|e| e.into_inner()); (g.meter(), g.layers()) }; if ly != seen { let _ = h3.emit("layers", ly.clone()); seen = ly } if phone::VISIBLE.load(Ordering::Relaxed) { let _ = h3.emit("meter", m); } });
        std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(8)); loop { if eng(&h.state::<App>()).s.auto_update { update::check(&h) } std::thread::sleep(Duration::from_secs(12 * 3600)) } });
        Ok(())
    })
    .invoke_handler(tauri::generate_handler![boot, set_chain, set_volume, set_mute, set_live, select_device, set_metro, looper, layer, set_tuner, record, recordings, rename_recording, delete_recording, share_recording, play, open_folder, pick_ir, amp_volume, amp_follow, update_check, update_install, gemini_key, gemini_make, gemini_site, close_choice, save_preset, rename_preset, delete_preset, set_option, show_main, quit, ready, bars, allow_mic, buzz])
    .build(tauri::generate_context!()).expect("Riffline couldn't start").run(|_, e| if let tauri::RunEvent::Exit = e { leave() });
}
#[cfg(desktop)] pub fn run() {
    let mut s = settings::load(); let (amp_on, keys) = (s.amp_control, s.hotkeys);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open_main(app)))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app, sc, ev| if ev.state() == ShortcutState::Pressed {
            let app = app.clone(); let mute = sc.matches(tauri_plugin_global_shortcut::Modifiers::CONTROL | tauri_plugin_global_shortcut::Modifiers::ALT, tauri_plugin_global_shortcut::Code::KeyM);
            std::thread::spawn(move || if mute { eng(&app.state::<App>()).toggle_mute(); push(&app) } else { toggle_record(&app) });
        }).build())
        .setup(move |app| {
            let h = app.handle().clone(); let h2 = h.clone(); let amp = Amp::start(amp_on, watch(h2)); app.manage(update::Updates::default());
            let v = app.package_info().version.to_string(); UPDATED.store(s.version != v || update::news(&h).state == "failed", Ordering::Relaxed); let new = s.version != v; s.version = v;
            let e = Arc::new(Mutex::new(Engine::new(s))); if new { e.lock().unwrap_or_else(|e| e.into_inner()).touch() } app.manage(App { eng: e.clone(), amp, trail: Mutex::new(Trail::from(&settings::load_trail())), presets: Mutex::new(settings::load_presets()), quitting: AtomicBool::new(false), last: Mutex::new(Status::default()) });
            // Windows open only now: a page that loads before the state exists would fail to start.
            for c in app.config().app.windows.clone() { tauri::WebviewWindowBuilder::from_config(app.handle(), &c)?.build()?; }
            { let h = h.clone(); std::thread::spawn(move || if let Some(t) = settings::lost() { std::thread::sleep(Duration::from_secs(3)); let _ = h.emit("problem", t); }); }
            if keys { if let Err(e) = hotkeys(&h, true) { let h = h.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(3)); let _ = h.emit("problem", e); }); } }
            let menu = Menu::with_items(app, &[&MenuItem::with_id(app, "open", "Open Riffline", true, None::<&str>)?, &MenuItem::with_id(app, "mini", "Mini player", true, None::<&str>)?, &MenuItem::with_id(app, "mute", "Mute or unmute", true, None::<&str>)?, &MenuItem::with_id(app, "quit", "Quit Riffline", true, None::<&str>)?])?;
            TrayIconBuilder::with_id("tray").icon(app.default_window_icon().unwrap().clone()).tooltip("Riffline").menu(&menu).show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() { "open" => open_main(app), "mini" => { let on = { let a = app.state::<App>(); let mut e = eng(&a); e.s.mini = !e.s.mini; e.touch(); e.s.mini }; show_mini(app, on); sync(app, "rust") } "mute" => { eng(&app.state::<App>()).toggle_mute(); push(app) } "quit" => quit_app(app), _ => {} })
                .on_tray_icon_event(|t, e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { open_main(t.app_handle()) }).build(app)?;
            let (e1, h1) = (e.clone(), h.clone()); std::thread::spawn(move || loop { let said = { let mut e = e1.lock().unwrap_or_else(|e| e.into_inner()); e.tick(); e.said.take() }; match said { Some(Ok(n)) => { let _ = h1.emit("saved", n); } Some(Err(e)) => { let _ = h1.emit("problem", e); } None => {} } push(&h1); std::thread::sleep(Duration::from_millis(900)) });
            let mut seen = vec![]; std::thread::spawn(move || loop { std::thread::sleep(Duration::from_millis(30)); let vis = ["main", "mini"].iter().any(|l| h.get_webview_window(l).map_or(false, |w| w.is_visible().unwrap_or(false))); let (m, ly) = { let mut g = e.lock().unwrap_or_else(|e| e.into_inner()); (g.meter(), g.layers()) }; if ly != seen { let _ = h.emit("layers", ly.clone()); seen = ly } if vis { let _ = h.emit("meter", m); } });
            // Looks for a new version shortly after opening, then twice a day.
            let h = app.handle().clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(8)); loop { let on = eng(&h.state::<App>()).s.auto_update; if on && std::env::var_os("RIFFLINE_DATA").is_none() { tauri::async_runtime::block_on(update::check(h.clone())) } std::thread::sleep(Duration::from_secs(12 * 3600)) } });
            Ok(())
        })
        .on_window_event(|w, ev| if let WindowEvent::CloseRequested { api, .. } = ev {
            let app = w.app_handle(); let a = app.state::<App>(); if a.quitting.load(Ordering::Relaxed) { return } api.prevent_close();
            if w.label() == "mini" { { let mut e = eng(&a); e.s.mini = false; e.touch(); } let _ = w.hide(); sync(app, "rust") } else { let (tray, asked) = { let e = eng(&a); (e.s.tray, e.s.close_asked || !e.s.onboarded) }; if !tray { quit_app(app) } else if asked { hide_main(app) } else { let _ = app.emit("ask-close", ()); } }
        })
        .invoke_handler(tauri::generate_handler![boot, set_chain, set_volume, set_mute, set_live, select_device, set_metro, looper, layer, set_tuner, record, recordings, rename_recording, delete_recording, share_recording, play, open_folder, pick_ir, amp_volume, amp_follow, update_check, update_install, gemini_key, gemini_make, gemini_site, close_choice, save_preset, rename_preset, delete_preset, set_option, show_main, quit, ready, bars, allow_mic, buzz])
        .run(tauri::generate_context!()).expect("Riffline couldn't start");
}
