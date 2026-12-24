//! Quick taps with three or four fingers. macOS gives those no meaning of their own: it uses one finger to click,
//! two for the second click, and three or four only when they move.
use crate::engine::Contact;

const LAND: f64 = 0.12; // all fingers down within this
const LIFT: f64 = 0.28; // and up again within this
const STILL: f32 = 0.04; // further than this is a swipe

/// Watches every touch, anywhere on the trackpad, and speaks only when one turns out to be such a tap.
#[derive(Default)]
pub struct Taps { seen: Vec<(i32, f32, f32)>, most: usize, start: f64, spoiled: bool }

impl Taps {
    pub const fn new() -> Self { Taps { seen: vec![], most: 0, start: 0.0, spoiled: false } }

    /// The number of fingers, on the frame where the last one lifts.
    pub fn frame(&mut self, contacts: &[Contact], t: f64, aspect: f32) -> Option<u8> {
        if contacts.is_empty() {
            let n = self.seen.len();
            // As many fingers down at once as there were in all, or it was a roll of the hand.
            let hit = !self.spoiled && (3..=4).contains(&n) && self.most == n && t - self.start <= LIFT;
            self.seen.clear();
            return hit.then_some(n as u8);
        }
        if self.seen.is_empty() { (self.start, self.most, self.spoiled) = (t, 0, false); }
        if self.spoiled { return None; }
        for c in contacts {
            match self.seen.iter().find(|s| s.0 == c.id) {
                Some(&(_, x, y)) => self.spoiled |= ((c.x - x) * aspect).hypot(c.y - y) > STILL,
                None => { self.spoiled |= t - self.start > LAND || self.seen.len() == 4; self.seen.push((c.id, c.x, c.y)); }
            }
        }
        self.most = self.most.max(contacts.len());
        None
    }
}
