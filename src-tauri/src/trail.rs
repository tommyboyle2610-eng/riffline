//! Remembers where the amp sim was before Riffline put sounds on it, so it can go back there with any unsaved edits.
use crate::{amp::{valid, Raw}, settings::{hex, unhex, Chain}};
use serde::{Deserialize, Serialize};

/// What the player last sent to the amp sim, and the Riffline sound to come back to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct Sent { pub name: String, pub slot: u8, pub own: bool, pub playing: bool, pub chain: Chain, pub preset: Option<String> }
struct Save { slot: u8, home: u8, live: Raw }
/// `start` is where the amp sim goes back to, and `last` is the slot Riffline left it on.
#[derive(Default)] pub struct Trail { saves: Vec<Save>, start: Option<(u8, Raw)>, last: u8, pub sent: Option<Sent>, mine: Vec<String> }
#[derive(Serialize, Deserialize)] struct Kept { home: u8, live: String, last: u8, sent: Option<Sent> }
#[derive(Default, Serialize, Deserialize)] #[serde(default)] struct File { start: Option<Kept>, mine: Vec<String> }
/// Where the amp sim should be, and what to remember once it's there.
#[derive(Debug, PartialEq)] pub struct Move { pub slot: u8, pub live: Raw, start: Option<(u8, Raw)> }
/// Everything on the amp sim switched off, so Riffline's own amp gets the plain guitar.
pub fn dry(mut r: Raw) -> Raw { r[8..14].fill(0); r }
impl Trail {
    /// A sound was stored in `slot` while the amp sim was on `home` playing `live`.
    pub fn saved(&mut self, slot: u8, home: u8, live: Raw, sent: Option<Sent>) {
        if self.start.is_some() && self.last != home { self.clear() } // the player has changed slot since
        if sent.is_some() { if self.start.is_none() { self.start = Some((home, live)) }
            // Adding effects to a sound that's already on the amp sim keeps the first Riffline sound to come back to.
            let old = self.sent.take(); self.sent = sent.map(|s| match old { Some(o) => Sent { chain: o.chain, preset: o.preset, ..s }, None => s }) }
        if self.start.is_some() { self.last = slot } self.saves.push(Save { slot, home, live })
    }
    /// A slot was put back while the amp sim was on `at`. Says where the amp sim should go, if it needs to move.
    pub fn undone(&mut self, slot: u8, at: u8) -> Option<(u8, Option<Raw>)> {
        let was = self.saves.iter().rposition(|x| x.slot == slot).map(|i| { let s = self.saves.remove(i); for x in &mut self.saves[i..] { if x.home == slot { x.home = s.home; x.live = s.live } } s });
        if self.sent.as_ref().is_some_and(|s| s.slot == slot) { self.sent = None }
        if at != slot { if self.last == slot { self.clear() } return None }
        let Some(s) = was else { self.clear(); return Some((slot, None)) };
        if self.start == Some((s.home, s.live)) { self.clear() } else { self.last = s.home } Some((s.home, Some(s.live)))
    }
    /// Notes a sound that came from Riffline, so it's never mistaken for the player's own.
    pub fn made(&mut self, r: &Raw) { let h = hex(&r[2..]); self.mine.retain(|x| *x != h); self.mine.push(h); if self.mine.len() > 200 { self.mine.remove(0); } }
    pub fn is_mine(&self, r: &Raw) -> bool { let h = hex(&r[2..]); self.mine.contains(&h) }
    /// The player's own amp sim sound, even while its blocks are switched off for Riffline's amp.
    pub fn own(&self, at: u8, live: Raw) -> Raw { match self.start { Some((_, l)) if self.sent.is_none() && self.last == at => l, _ => live } }
    /// Works out where the amp sim should be for a signal path. With Riffline's amp its blocks go off, or two amps would stack up.
    /// `fresh` is set when the player picks a Riffline sound, which means leaving one that's playing on the amp sim. `orig` gives a slot's sound from before Riffline.
    pub fn follow(&mut self, mode: u8, fresh: bool, at: u8, live: Raw, orig: impl Fn(u8) -> Option<Raw>) -> Option<Move> {
        if self.start.is_some() && at != self.last { self.clear() }
        if self.sent.is_some() && !fresh && mode < 2 { return None }
        let (slot, real) = match self.start { Some(s) => s, None if (fresh || mode == 2) && self.is_mine(&live) => (at, orig(at).unwrap_or(live)), None => (at, live) };
        let want = if mode == 2 { dry(real) } else { real }; Some(Move { slot, live: want, start: (want != real).then_some((slot, real)) })
    }
    pub fn moved(&mut self, m: &Move) { self.sent = None; self.start = m.start; self.last = m.slot }
    pub fn clear(&mut self) { self.start = None; self.sent = None }
    /// Survives a restart, so picking a sound later still can't stack two amps.
    pub fn text(&self) -> String { serde_json::to_string(&File { start: self.start.map(|(home, live)| Kept { home, live: hex(&live), last: self.last, sent: self.sent.clone() }), mine: self.mine.clone() }).unwrap() }
    pub fn from(t: &str) -> Trail {
        // 1.0.3 kept only the start.
        let f = match serde_json::from_str::<Option<Kept>>(t) { Ok(Some(k)) => File { start: Some(k), mine: vec![] }, _ => serde_json::from_str::<File>(t).unwrap_or_default() }; let mut r = Trail { mine: f.mine, ..Default::default() };
        if let Some(k) = f.start { if let Some(live) = unhex(&k.live).and_then(|b| valid(&b)) { if k.home < crate::amp::SLOTS { r.start = Some((k.home, live)); r.last = k.last; r.sent = k.sent } } } r
    }
}

#[cfg(test)]
mod tests {
    impl Trail { fn back(&mut self, at: u8) -> Option<(u8, Raw)> { if self.start.is_some() && at != self.last { self.clear() } self.start } }
    use super::*; use crate::amp::SIZE;
    fn raw(v: u8) -> Raw { let mut r = [0u8; SIZE]; r[0] = v; for i in 0..6 { r[2 + i] = i as u8 } r }
    fn sent(slot: u8) -> Option<Sent> { Some(Sent { name: "x".into(), slot, own: false, playing: true, chain: Chain::default(), preset: None }) }
    #[test] fn returns_to_the_start_after_several_saves() { let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); t.saved(12, 10, raw(2), sent(12)); assert_eq!(t.back(12), Some((7, raw(1)))) }
    #[test] fn own_saves_in_between_keep_the_way_back() { let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); t.saved(20, 10, raw(2), None); assert_eq!(t.back(20), Some((7, raw(1)))); let mut t = Trail::default(); t.saved(20, 7, raw(1), None); assert_eq!(t.back(20), None) }
    #[test] fn undo_in_order() { let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); t.saved(12, 10, raw(2), sent(12)); assert_eq!(t.undone(12, 12), Some((10, Some(raw(2))))); assert_eq!(t.back(10), Some((7, raw(1)))); assert_eq!(t.undone(10, 10), Some((7, Some(raw(1))))); assert_eq!(t.back(7), None) }
    #[test] fn undo_out_of_order_skips_the_undone_sound() { let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); t.saved(12, 10, raw(2), sent(12)); assert_eq!(t.undone(10, 12), None); assert_eq!(t.undone(12, 12), Some((7, Some(raw(1))))); assert_eq!(t.back(7), None) }
    #[test] fn same_slot_twice_and_the_current_slot() { let mut t = Trail::default(); t.saved(7, 7, raw(1), sent(7)); t.saved(7, 7, raw(2), sent(7)); assert_eq!(t.undone(7, 7), Some((7, Some(raw(2))))); assert_eq!(t.undone(7, 7), Some((7, Some(raw(1))))); assert_eq!(t.undone(7, 7), Some((7, None))) }
    #[test] fn changing_slot_by_hand_ends_the_trail() {
        let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); assert_eq!(t.back(3), None); assert!(t.sent.is_none());
        let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); assert_eq!(t.undone(10, 3), None); t.saved(12, 10, raw(5), sent(12)); assert_eq!(t.back(12), Some((10, raw(5))));
        let mut t = Trail::default(); t.saved(10, 7, raw(1), sent(10)); t.saved(12, 3, raw(5), sent(12)); assert_eq!(t.back(12), Some((3, raw(5))));
    }
    #[test] fn survives_a_restart() { let mut t = Trail::default(); assert_eq!(Trail::from(&t.text()).start, None); t.saved(10, 7, raw(1), sent(10)); let mut u = Trail::from(&t.text()); assert_eq!(u.sent, sent(10)); assert_eq!(u.back(10), Some((7, raw(1)))); for bad in ["", "{}", "{\"home\":7,\"live\":\"zz\",\"last\":1}"] { assert!(Trail::from(bad).start.is_none()) } }
    fn on(v: u8) -> Raw { let mut r = raw(v); r[9] = 1; r[13] = 1; r[32] = v; r }
    #[test] fn riffline_amp_switches_the_amp_sim_off_and_back() {
        let mut t = Trail::default(); let m = t.follow(2, true, 7, on(9), |_| None).unwrap(); assert_eq!((m.slot, m.live), (7, dry(on(9)))); t.moved(&m); assert_eq!(t.own(7, dry(on(9))), on(9), "own sound is never saved switched off");
        let m = t.follow(2, true, 7, dry(on(9)), |_| None).unwrap(); assert_eq!(m.live, dry(on(9))); t.moved(&m);
        let mut u = Trail::from(&t.text()); let m = u.follow(0, false, 7, dry(on(9)), |_| None).unwrap(); assert_eq!((m.slot, m.live), (7, on(9))); u.moved(&m); assert!(u.start.is_none());
        t.saved(20, 7, dry(on(9)), sent(20)); assert_eq!(t.follow(0, false, 20, on(3), |_| None), None, "sending leaves it playing"); let m = t.follow(1, true, 20, on(3), |_| None).unwrap(); assert_eq!((m.slot, m.live), (7, on(9)));
    }
    #[test] fn riffline_sounds_are_not_taken_for_the_players_own() {
        let mut t = Trail::default(); t.made(&on(5)); let mut t = Trail::from(&t.text()); // Restarted, and still on a slot Riffline filled.
        assert_eq!(t.follow(1, true, 78, on(5), |_| Some(raw(1))).unwrap().live, raw(1)); assert_eq!(t.follow(1, false, 78, on(5), |_| Some(raw(1))).unwrap().live, on(5)); assert_eq!(t.follow(1, true, 78, on(6), |_| Some(raw(1))).unwrap().live, on(6));
        let mut louder = on(5); louder[0] = 40; assert!(t.is_mine(&louder));
    }
    #[test] fn undo_after_riffline_amp_goes_back_to_it() { let mut t = Trail::default(); let m = t.follow(2, true, 7, on(9), |_| None).unwrap(); t.moved(&m); t.saved(20, 7, dry(on(9)), sent(20)); assert_eq!(t.undone(20, 20), Some((7, Some(dry(on(9)))))); assert_eq!(t.follow(0, false, 7, dry(on(9)), |_| None).unwrap().live, on(9)) }
}
