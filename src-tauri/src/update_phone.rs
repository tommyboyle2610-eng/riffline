//! Looks for a new version of the Android app. A sideloaded app can't replace itself quietly, so this opens the download in the browser.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

const LATEST: &str = "https://raw.githubusercontent.com/tommyboyle2610-eng/riffline/main/android.json";
/// Downloads are only ever opened from here, whatever the file above says.
const HOME: &str = "https://github.com/tommyboyle2610-eng/riffline/releases/";

/// `state`: idle, checking, ready, current or failed.
#[derive(Clone, Serialize)] pub struct News { pub state: &'static str, pub version: String, pub notes: String, pub error: String, pub portable: bool }
#[derive(Deserialize)] struct Latest { version: String, #[serde(default)] notes: String, url: String }
pub struct Updates { news: Mutex<News>, url: Mutex<String> }
impl Default for Updates { fn default() -> Self { Updates { news: Mutex::new(News { state: "idle", version: String::new(), notes: String::new(), error: String::new(), portable: false }), url: Mutex::new(String::new()) } } }
pub fn news(app: &AppHandle) -> News { app.state::<Updates>().news.lock().unwrap_or_else(|e| e.into_inner()).clone() }
fn tell(app: &AppHandle, f: impl FnOnce(&mut News)) { let n = { let u = app.state::<Updates>(); let mut n = u.news.lock().unwrap_or_else(|e| e.into_inner()); f(&mut n); n.clone() }; let _ = app.emit("update", n); }
fn parts(v: &str) -> Vec<u32> { v.trim_start_matches('v').split('.').map(|x| x.parse().unwrap_or(0)).collect() }

pub fn check(app: &AppHandle) {
    if matches!(news(app).state, "checking" | "ready") { return } tell(app, |n| { n.state = "checking"; n.error.clear() });
    let got = crate::gemini::agent(30).get(LATEST).call().ok().filter(|r| r.status().is_success()).and_then(|mut r| r.body_mut().read_json::<Latest>().ok());
    match got {
        Some(l) if parts(&l.version) > parts(&app.package_info().version.to_string()) && l.url.starts_with(HOME) => { *app.state::<Updates>().url.lock().unwrap_or_else(|e| e.into_inner()) = l.url; tell(app, |n| { n.state = "ready"; n.version = l.version; n.notes = l.notes.chars().take(600).collect() }) }
        Some(_) => tell(app, |n| n.state = "current"),
        None => tell(app, |n| { n.state = "failed"; n.error = "Couldn't check for updates. Check your internet connection, or try again later.".into() }),
    }
}
pub fn install(app: &AppHandle) -> Result<(), String> { let u = app.state::<Updates>().url.lock().unwrap_or_else(|e| e.into_inner()).clone(); if u.is_empty() { return Err("There's no update ready.".into()) } crate::phone::ask("open", &u).map(|_| ()) }
