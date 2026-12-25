//! Updates from Riffline's GitHub releases. A new version is downloaded and its signature checked in the background;
//! nothing is installed until the player says so, because that stops the sound for a moment.
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// `state`: idle, checking, downloading, ready, current, failed or installing.
#[derive(Clone, Serialize)] pub struct News { pub state: &'static str, pub version: String, pub notes: String, pub error: String, /** This copy was never installed, so updating installs Riffline. */ pub portable: bool }
/// Tells the copy that opens after a failed install what happened.
const FAILED: &str = "RIFFLINE_UPDATE_FAILED";
pub struct Updates { news: Mutex<News>, got: Mutex<Option<(Update, Vec<u8>)>> }
impl Default for Updates { fn default() -> Self { let portable = !std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("uninstall.exe").exists())).unwrap_or(false); let failed = std::env::var_os(FAILED).is_some(); std::env::remove_var(FAILED); Updates { news: Mutex::new(News { state: if failed { "failed" } else { "idle" }, version: String::new(), notes: String::new(), error: if failed { "The update couldn't be installed, so you're still on the old version. Try again.".into() } else { String::new() }, portable }), got: Mutex::new(None) } } }
pub fn news(app: &AppHandle) -> News { app.state::<Updates>().news.lock().unwrap_or_else(|e| e.into_inner()).clone() }
fn tell(app: &AppHandle, f: impl FnOnce(&mut News)) { let n = { let u = app.state::<Updates>(); let mut n = u.news.lock().unwrap_or_else(|e| e.into_inner()); f(&mut n); n.clone() }; let _ = app.emit("update", n); }

pub async fn check(app: AppHandle) {
    { let u = app.state::<Updates>(); let mut n = u.news.lock().unwrap_or_else(|e| e.into_inner()); if matches!(n.state, "checking" | "downloading" | "ready" | "installing") { return } n.state = "checking"; n.error.clear(); }
    tell(&app, |_| {}); let fail = |app: &AppHandle, e: &str| { let e = e.to_string(); tell(app, |n| { n.state = "failed"; n.error = e }) };
    let found = match app.updater_builder().timeout(std::time::Duration::from_secs(180)).build() { Ok(u) => u.check().await, Err(e) => Err(e) };
    match found {
        Err(_) => fail(&app, "Couldn't check for updates. Check your internet connection."),
        Ok(None) => tell(&app, |n| n.state = "current"),
        Ok(Some(u)) => {
            let (v, notes) = (u.version.clone(), u.body.clone().unwrap_or_default()); tell(&app, |n| { n.state = "downloading"; n.version = v; n.notes = notes.chars().take(600).collect() });
            match u.download(|_, _| {}, || {}).await { Ok(b) => { *app.state::<Updates>().got.lock().unwrap_or_else(|e| e.into_inner()) = Some((u, b)); tell(&app, |n| n.state = "ready") } Err(_) => fail(&app, "The update didn't download properly. Try again.") }
        }
    }
}
/// `settle` stops the sound and lets go of the amp sim. The installer then closes and reopens Riffline.
pub fn install(app: &AppHandle, settle: impl FnOnce()) -> Result<(), String> {
    let (u, b) = app.state::<Updates>().got.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or("There's no update ready to install.")?;
    tell(app, |n| n.state = "installing"); settle(); if u.install(b).is_err() { std::env::set_var(FAILED, "1"); app.restart() } Ok(())
}
