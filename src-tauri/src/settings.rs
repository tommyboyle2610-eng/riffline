use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Everything that shapes the tone. Copy, so it can cross into the audio thread without allocating.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Chain {
    pub mode: u8, // 0 direct, 1 effects, 2 full amp
    pub trim: f32,
    pub gate_on: bool, pub gate: f32,
    pub comp_on: bool, pub comp: f32,
    pub drive_on: bool, pub drive: f32, pub drive_tone: f32, pub drive_level: f32,
    // Extra pedals: overdrive boost, high gain, fuzz, metalcore and tremolo.
    pub od_on: bool, pub od: f32, pub od_tone: f32, pub od_level: f32,
    pub hg_on: bool, pub hg: f32, pub hg_tone: f32, pub hg_level: f32,
    pub fz_on: bool, pub fz: f32, pub fz_tone: f32, pub fz_level: f32,
    pub mc_on: bool, pub mc: f32, pub mc_low: f32, pub mc_high: f32, pub mc_level: f32,
    pub tr_on: bool, pub tr_rate: f32, pub tr_depth: f32,
    pub amp: u8, pub gain: f32, pub bass: f32, pub mid: f32, pub treble: f32, pub presence: f32, pub master: f32,
    pub cab_on: bool, pub cab: u8, // 6 = loaded impulse response
    pub eq_on: bool, pub eq: [f32; 5],
    pub chorus_on: bool, pub chorus_rate: f32, pub chorus_depth: f32, pub chorus_mix: f32,
    pub delay_on: bool, pub delay_ms: f32, pub delay_fb: f32, pub delay_mix: f32,
    pub reverb_on: bool, pub reverb_size: f32, pub reverb_mix: f32,
}
impl Default for Chain {
    fn default() -> Self {
        Chain {
            mode: 0, trim: 0.0, gate_on: false, gate: -62.0, comp_on: false, comp: 4.0,
            drive_on: false, drive: 4.0, drive_tone: 5.0, drive_level: 5.0,
            od_on: false, od: 3.0, od_tone: 5.0, od_level: 6.0, hg_on: false, hg: 5.0, hg_tone: 5.0, hg_level: 5.0, fz_on: false, fz: 6.0, fz_tone: 5.0, fz_level: 5.0,
            mc_on: false, mc: 6.0, mc_low: 5.0, mc_high: 5.0, mc_level: 5.0, tr_on: false, tr_rate: 5.0, tr_depth: 6.0,
            amp: 0, gain: 4.0, bass: 5.0, mid: 5.0, treble: 5.0, presence: 5.0, master: 5.0,
            cab_on: true, cab: 0, eq_on: false, eq: [0.0; 5],
            chorus_on: false, chorus_rate: 0.8, chorus_depth: 5.0, chorus_mix: 40.0,
            delay_on: false, delay_ms: 380.0, delay_fb: 35.0, delay_mix: 25.0,
            reverb_on: false, reverb_size: 5.0, reverb_mix: 20.0,
        }
    }
}
impl Chain {
    /// Clamp to legal ranges and replace non-finite numbers, whatever the UI or a file sent.
    pub fn sane(mut self) -> Self {
        let d = Chain::default();
        fn c(v: &mut f32, lo: f32, hi: f32, d: f32) { *v = if v.is_finite() { v.clamp(lo, hi) } else { d } }
        self.mode = self.mode.min(2); self.amp = self.amp.min(7); self.cab = self.cab.min(6);
        c(&mut self.trim, -12.0, 24.0, d.trim); c(&mut self.gate, -90.0, -20.0, d.gate);
        for v in [&mut self.comp, &mut self.drive, &mut self.drive_tone, &mut self.drive_level, &mut self.od, &mut self.od_tone, &mut self.od_level, &mut self.hg, &mut self.hg_tone, &mut self.hg_level, &mut self.fz, &mut self.fz_tone, &mut self.fz_level,
                  &mut self.mc, &mut self.mc_low, &mut self.mc_high, &mut self.mc_level, &mut self.tr_depth, &mut self.gain, &mut self.bass, &mut self.mid,
                  &mut self.treble, &mut self.presence, &mut self.master, &mut self.chorus_depth, &mut self.reverb_size] { c(v, 0.0, 10.0, 5.0) }
        for v in self.eq.iter_mut() { c(v, -12.0, 12.0, 0.0) }
        c(&mut self.tr_rate, 0.5, 12.0, d.tr_rate); c(&mut self.chorus_rate, 0.1, 6.0, d.chorus_rate); c(&mut self.delay_ms, 40.0, 1200.0, d.delay_ms);
        c(&mut self.delay_fb, 0.0, 85.0, d.delay_fb);
        for v in [&mut self.chorus_mix, &mut self.delay_mix, &mut self.reverb_mix] { c(v, 0.0, 100.0, 20.0) }
        self
    }
    /// Fields that switch rather than glide; changing them needs a short fade to avoid a click.
    pub fn switches(&self) -> (u8, bool, bool, bool, u8, bool, u8, bool, [bool; 4]) {
        (self.mode, self.gate_on, self.comp_on, self.drive_on, self.amp, self.cab_on, self.cab, self.eq_on, [self.od_on, self.hg_on, self.fz_on, self.mc_on])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub chain: Chain,
    pub input_id: Option<String>, pub output_id: Option<String>,
    pub out_volumes: HashMap<String, f32>,
    /// Extra milliseconds each output has turned out to need to avoid dropouts.
    pub margins: HashMap<String, f32>,
    pub theme: String, pub onboarded: bool, pub advanced: bool,
    pub auto_connect: bool, pub tray: bool, pub close_asked: bool, pub mini: bool, pub hotkeys: bool, pub autostart: bool,
    pub auto_update: bool, pub amp_control: bool, pub low_latency: bool, pub reduce_motion: bool,
    pub extra_buffer: f32,
    pub bpm: f32, pub beats: u8, pub metro_vol: f32, pub loop_vol: f32, pub tuner_mute: bool,
    pub ir_path: Option<String>, pub preset: Option<String>,
    /// The version that ran last, so the first start after an update can be seen.
    pub version: String,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            chain: Chain::default(), input_id: None, output_id: None, out_volumes: HashMap::new(), margins: HashMap::new(),
            theme: "studio".into(), onboarded: false, advanced: false, auto_connect: true, tray: true, close_asked: false, mini: false, hotkeys: true, autostart: false,
            auto_update: true, amp_control: true, low_latency: true, reduce_motion: false, extra_buffer: 0.0,
            bpm: 100.0, beats: 4, metro_vol: 0.5, loop_vol: 0.9, tuner_mute: true, ir_path: None, preset: Some("Straight through".into()), version: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub name: String, #[serde(default)] pub style: String, pub chain: Chain,
    /// Volume to set on the amp sim itself when this preset is picked.
    #[serde(default)] pub amp_volume: Option<u16>,
    #[serde(default)] pub factory: bool,
}

pub fn load_trail() -> String { std::fs::read_to_string(dir().join("amp-trail.json")).unwrap_or_default() }
pub fn save_trail(s: String) { let _ = write("amp-trail.json", s); }
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
pub fn unhex(s: &str) -> Option<Vec<u8>> { if s.len() % 2 != 0 || !s.is_ascii() { return None } (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect() }

#[cfg(target_os = "android")] pub fn dir() -> PathBuf { crate::phone::files() }
#[cfg(not(target_os = "android"))] pub fn dir() -> PathBuf {
    // RIFFLINE_DATA lets a test copy keep its files away from the real ones.
    let d = std::env::var_os("RIFFLINE_DATA").map(PathBuf::from).unwrap_or_else(|| dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Riffline"));
    let _ = std::fs::create_dir_all(&d); d
}
fn write(name: &str, s: String) -> Result<(), String> {
    let p = dir().join(name); let t = dir().join(format!("{name}.tmp"));
    std::fs::write(&t, s).and_then(|_| std::fs::rename(&t, &p)).map_err(|e| format!("Couldn't save {name}: {e}"))
}
/// Files that couldn't be read this time, so the player can be told where the old ones went.
pub static DAMAGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
/// What to say about them, if there's anything to say.
pub fn lost() -> Option<String> { let l = std::mem::take(&mut *DAMAGED.lock().unwrap_or_else(|e| e.into_inner())); let what = |f: &str| if f == "presets.json" { "presets" } else { "settings" }; (!l.is_empty()).then(|| format!("Riffline couldn't read your {}, so it's starting fresh. {}", l.iter().map(|f| what(f)).collect::<Vec<_>>().join(" and "), if cfg!(windows) { format!("What was there is kept in {}.", dir().to_string_lossy()) } else { String::new() })) }
fn read<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    let p = dir().join(name); let s = std::fs::read_to_string(&p).ok()?;
    match serde_json::from_str(&s) { Ok(v) => Some(v), Err(_) => { DAMAGED.lock().unwrap_or_else(|e| e.into_inner()).push(name.into()); let _ = std::fs::rename(&p, dir().join(format!("{name}.damaged"))); None } }
}
pub fn load() -> Settings { let mut s: Settings = read("settings.json").unwrap_or_default(); s.chain = s.chain.sane(); s }
pub fn save(s: &Settings) -> Result<(), String> { write("settings.json", serde_json::to_string_pretty(s).unwrap()) }
pub fn load_presets() -> Vec<Preset> { read("presets.json").unwrap_or_default() }
/// A preset name as it's stored. Built-in names are taken.
pub fn preset_name(name: &str) -> Result<String, String> {
    let name = name.trim().chars().take(32).collect::<String>().trim_end().to_string(); if name.is_empty() { return Err("Give the preset a name.".into()) }
    if factory().iter().any(|p| p.name.eq_ignore_ascii_case(&name)) { return Err("That name belongs to a built-in preset. Pick another.".into()) } Ok(name)
}
/// Renames one of the player's own presets where it is in the list. Its sound stays the same.
pub fn rename_preset(all: &[Preset], from: &str, to: &str) -> Result<(Vec<Preset>, String), String> {
    let to = preset_name(to)?; let i = all.iter().position(|p| p.name == from).ok_or("Only presets you've made can be renamed.")?;
    if all.iter().enumerate().any(|(n, p)| n != i && p.name.to_lowercase() == to.to_lowercase()) { return Err("You already have a preset with that name.".into()) }
    let mut v = all.to_vec(); v[i].name = to.clone(); Ok((v, to))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn mine(n: &str, gain: f32) -> Preset { Preset { name: n.into(), style: "Yours".into(), chain: Chain { gain, ..Chain::default() }, amp_volume: Some(40), factory: false } }
    #[test] fn renaming_keeps_the_sound_and_place() {
        let all = [mine("One", 1.0), mine("Two", 2.0), mine("Three", 3.0)]; let (v, n) = rename_preset(&all, "Two", "  Porch  ").unwrap();
        assert_eq!(n, "Porch"); assert_eq!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["One", "Porch", "Three"]); assert_eq!((v[1].chain, v[1].amp_volume), (all[1].chain, Some(40)));
        assert_eq!(rename_preset(&all, "Two", "TWO").unwrap().1, "TWO", "changing capitals is fine");
    }
    #[test] fn bad_renames_are_refused() {
        let all = [mine("One", 1.0), mine("Two", 2.0)]; let built_in = factory()[1].name.clone();
        for (from, to) in [("Two", "one"), ("Two", "  "), ("Two", built_in.to_uppercase().as_str()), (built_in.as_str(), "Mine"), ("Gone", "Mine")] { assert!(rename_preset(&all, from, to).is_err(), "{from} to {to}") }
        assert_eq!(rename_preset(&all, "Two", &"é".repeat(50)).unwrap().1.chars().count(), 32);
    }
}
pub fn save_presets(p: &[Preset]) -> Result<(), String> { write("presets.json", serde_json::to_string_pretty(p).unwrap()) }

pub fn factory() -> Vec<Preset> {
    let b = Chain::default();
    let p = |name: &str, style: &str, chain: Chain| Preset { name: name.into(), style: style.into(), chain, amp_volume: None, factory: true };
    let amp = Chain { mode: 2, gate_on: true, reverb_on: true, reverb_mix: 14.0, ..b };
    vec![
        p("Straight through", "Direct", b),
        p("Quiet room", "Effects", Chain { mode: 1, gate_on: true, reverb_on: true, reverb_size: 3.5, reverb_mix: 16.0, ..b }),
        p("Wide chorus", "Effects", Chain { mode: 1, chorus_on: true, chorus_mix: 45.0, reverb_on: true, reverb_mix: 18.0, ..b }),
        p("Dotted echoes", "Effects", Chain { mode: 1, delay_on: true, delay_ms: 450.0, delay_fb: 42.0, delay_mix: 30.0, reverb_on: true, reverb_mix: 20.0, ..b }),
        p("Sunday clean", "Clean", Chain { amp: 0, gain: 2.5, cab: 0, treble: 5.5, comp_on: true, comp: 3.5, ..amp }),
        p("Late jazz", "Clean", Chain { amp: 7, gain: 2.5, treble: 3.0, mid: 6.0, cab: 1, ..amp }),
        p("Chime box", "Clean", Chain { amp: 2, gain: 3.5, treble: 6.5, cab: 1, chorus_on: true, chorus_mix: 22.0, ..amp }),
        p("Porch blues", "Crunch", Chain { amp: 1, gain: 5.0, mid: 6.0, cab: 0, reverb_mix: 20.0, ..amp }),
        p("Pub rock", "Crunch", Chain { amp: 3, gain: 5.0, mid: 6.5, cab: 2, ..amp }),
        p("Stadium lead", "Lead", Chain { amp: 4, gain: 6.5, mid: 6.5, cab: 2, delay_on: true, delay_ms: 420.0, delay_mix: 22.0, reverb_mix: 18.0, ..amp }),
        p("Singing sustain", "Lead", Chain { amp: 4, gain: 7.5, drive_on: true, drive: 3.0, drive_level: 6.0, cab: 1, delay_on: true, delay_mix: 18.0, ..amp }),
        p("Tight metal", "Metal", Chain { amp: 5, gain: 6.0, gate: -52.0, bass: 5.5, mid: 4.0, treble: 6.0, cab: 3, reverb_mix: 6.0, drive_on: true, drive: 1.5, drive_level: 6.5, ..amp }),
        p("Doom wall", "Metal", Chain { amp: 5, gain: 8.0, gate: -52.0, bass: 7.0, mid: 5.5, treble: 4.5, cab: 2, reverb_mix: 12.0, ..amp }),
        p("Slow tide", "Ambient", Chain { amp: 0, gain: 2.0, cab: 0, chorus_on: true, chorus_mix: 35.0, delay_on: true, delay_ms: 620.0, delay_fb: 55.0, delay_mix: 38.0, reverb_size: 9.0, reverb_mix: 48.0, gate_on: false, ..amp }),
        p("Round bass", "Bass", Chain { amp: 6, gain: 3.5, cab: 4, comp_on: true, comp: 5.0, reverb_on: false, ..amp }),
    ]
}
