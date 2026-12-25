//! Remembers the amp sim's own sound while its blocks are switched off for Riffline's amp, so they can be switched back on. Nothing is saved to the amp sim.
use crate::{amp::{valid, Raw, SLOTS}, settings::{hex, unhex}};
use serde::{Deserialize, Serialize};

/// The slot the amp sim was on and its sound, including unsaved edits, from before its blocks went off.
#[derive(Default)] pub struct Trail { start: Option<(u8, Raw)> }
#[derive(Serialize, Deserialize)] struct Kept { home: u8, live: String, /** The slot older versions left it on, if they had moved it */ #[serde(default)] last: Option<u8> }
#[derive(Default, Serialize, Deserialize)] #[serde(default)] struct File { start: Option<Kept> }
/// What the amp sim should play, and what to remember once it does.
#[derive(Debug, PartialEq)] pub struct Move { pub live: Raw, start: Option<(u8, Raw)> }
/// Everything on the amp sim switched off, so Riffline's own amp gets the plain guitar.
pub fn dry(mut r: Raw) -> Raw { r[8..14].fill(0); r }
impl Trail {
    /// Works out what the amp sim should play for a signal path. With Riffline's amp its blocks go off, or two amps would stack up.
    pub fn follow(&mut self, mode: u8, at: u8, live: Raw) -> Move {
        if self.start.is_some_and(|s| s.0 != at) { self.start = None } // The player has changed slot since.
        let mut real = self.start.map_or(live, |s| s.1); real[..2].copy_from_slice(&live[..2]); // its level is the player's to move at any time
        let want = if mode == 2 { dry(real) } else { real }; Move { live: want, start: (want != real).then_some((at, real)) }
    }
    pub fn moved(&mut self, m: &Move) { self.start = m.start }
    /// Survives a restart, so the amp sim's own sound isn't lost while its blocks are off.
    pub fn text(&self) -> String { serde_json::to_string(&File { start: self.start.map(|(home, live)| Kept { home, live: hex(&live), last: Some(home) }) }).unwrap() }
    pub fn from(t: &str) -> Trail {
        let f: File = serde_json::from_str(t).unwrap_or_default();
        Trail { start: f.start.filter(|k| k.home < SLOTS && k.last.is_none_or(|l| l == k.home)).and_then(|k| Some((k.home, unhex(&k.live).and_then(|b| valid(&b))?))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*; use crate::amp::SIZE;
    fn on(v: u8) -> Raw { let mut r = [0u8; SIZE]; for i in 0..6 { r[2 + i] = i as u8 } r[9] = 1; r[13] = 1; r[32] = v; r }
    #[test] fn riffline_amp_switches_the_amp_sim_off_and_back() {
        let mut t = Trail::default(); let m = t.follow(2, 7, on(9)); assert_eq!(m.live, dry(on(9))); t.moved(&m); let m = t.follow(2, 7, dry(on(9))); assert_eq!(m.live, dry(on(9))); t.moved(&m);
        let mut u = Trail::from(&t.text()); let m = u.follow(0, 7, dry(on(9))); assert_eq!(m.live, on(9), "after a restart too"); u.moved(&m); assert!(u.start.is_none()); assert_eq!(u.follow(1, 7, on(4)).live, on(4));
    }
    #[test] fn the_level_is_left_where_the_player_put_it() { let l = |v: u8, r: Raw| { let mut r = r; r[0] = v; r }; let mut t = Trail::default(); let m = t.follow(2, 7, l(100, on(9))); t.moved(&m); let m = t.follow(2, 7, l(40, dry(on(9)))); assert_eq!(m.live[0], 40); t.moved(&m); assert_eq!(t.follow(0, 7, l(40, dry(on(9)))).live, l(40, on(9))) }
    #[test] fn changing_slot_by_hand_is_respected() { let mut t = Trail::default(); let m = t.follow(2, 7, on(9)); t.moved(&m); assert_eq!(t.follow(0, 8, on(3)).live, on(3)); let m = t.follow(2, 8, on(3)); t.moved(&m); assert_eq!(t.follow(0, 8, dry(on(3))).live, on(3)) }
    #[test] fn reads_older_and_damaged_files() {
        let h = hex(&on(9)); let k = |last: u8| Trail::from(&format!("{{\"start\":{{\"home\":7,\"live\":\"{h}\",\"last\":{last},\"sent\":null}},\"mine\":[\"00\"]}}"));
        assert_eq!(k(7).start, Some((7, on(9)))); assert!(k(20).start.is_none(), "left on a saved slot, so it stays there"); for bad in ["", "{}", "null", "{\"start\":{\"home\":7,\"live\":\"zz\"}}", "{\"start\":{\"home\":200,\"live\":\"00\"}}"] { assert!(Trail::from(bad).start.is_none()) }
    }
}
