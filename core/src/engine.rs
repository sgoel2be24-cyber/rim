//! Turns raw contacts into gestures. Coordinates are 0..1 with the origin at the bottom left,
//! as the trackpad reports them. Time is in seconds.
use crate::config::{Config, Control, Corner, Edge, Spot};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact { pub id: i32, pub x: f32, pub y: f32 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub function: bool,
    pub alt: bool,
    pub shift: bool,
    /// A key went down a moment ago, so a touch in a corner is likely a palm.
    pub typing: bool,
    /// The trackpad is pressed down: a click, not a tap.
    pub pressed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    SlideStart { edge: Edge, control: Control },
    /// Signed share of a full sweep. Up and right are positive.
    Move { edge: Edge, control: Control, delta: f32 },
    /// One notch, +1 or -1.
    Step { edge: Edge, control: Control, dir: i32 },
    /// Velocity in sweeps per second at the moment of lifting.
    SlideEnd { edge: Edge, control: Control, velocity: f32 },
    DoubleTap(Spot),
    FanOpen(Corner),
    /// The slice the finger points at, or None while it is still in the corner.
    FanAim(Option<usize>),
    FanClose(Option<usize>),
}

const MOVE: f32 = 0.022; // travel before a touch becomes a slide
const CORNER: f32 = 0.16; // corner size, share of height
const TAP: f64 = 0.24;
const DOUBLE: f64 = 0.38;
const HOLD: f64 = 0.36;
const DEAD: f32 = 0.12; // closer than this points at nothing

#[derive(Clone, Copy, Debug)]
struct Track { id: i32, x0: f32, y0: f32, x: f32, y: f32, t0: f64, t: f64 }

#[derive(Clone, Copy, Debug)]
enum State {
    Idle,
    /// Not ours: wait for every finger to lift.
    Dead,
    Pending { tr: Track, corner: Option<Corner> },
    Slide { tr: Track, edge: Edge, control: Control, acc: f32, vel: f32, fired: bool },
    Fan { tr: Track, aim: Option<usize> },
}

pub struct Engine {
    state: State,
    /// Where and when the last quick tap was.
    last_tap: Option<(Spot, f64, f32, f32)>,
    /// Frames of this touch with the trackpad pressed down. One alone may be the click macOS makes of an earlier tap.
    pressed: u8,
    /// The last quick tap in a corner or on an edge, so the app can drop the click macOS makes of it.
    pub tapped: Option<(Spot, f64)>,
    /// Trackpad width divided by height.
    pub aspect: f32,
    /// Frames come from a Magic Mouse: only its two sides count.
    pub mouse: bool,
}

impl Default for Engine {
    fn default() -> Self { Engine { state: State::Idle, last_tap: None, pressed: 0, tapped: None, aspect: 1.6, mouse: false } }
}

impl Engine {
    pub fn sliding(&self) -> bool { matches!(self.state, State::Slide { .. } | State::Fan { .. }) }

    /// Forget the gesture in progress, closing whatever it had opened.
    pub fn cancel(&mut self) -> Vec<Event> {
        let out = match self.state {
            State::Slide { edge, control, .. } => vec![Event::SlideEnd { edge, control, velocity: 0.0 }],
            State::Fan { .. } => vec![Event::FanClose(None)],
            // Nothing is touching, so there is no lift to wait for.
            State::Idle => return vec![],
            _ => vec![],
        };
        self.state = State::Dead;
        out
    }

    fn corner_at(&self, x: f32, y: f32) -> Option<Corner> {
        if self.mouse { return None; }
        let cx = CORNER / self.aspect;
        match (x < cx, x > 1.0 - cx, y < CORNER, y > 1.0 - CORNER) {
            (true, _, _, true) => Some(Corner::Tl),
            (_, true, _, true) => Some(Corner::Tr),
            (true, _, true, _) => Some(Corner::Bl),
            (_, true, true, _) => Some(Corner::Br),
            _ => None,
        }
    }

    fn edge_for(&self, tr: &Track, vertical: bool, cfg: &Config) -> Option<Edge> {
        let (wx, wy) = (cfg.width / self.aspect, cfg.width);
        if vertical {
            if tr.y0 > cfg.area { return None; }
            if tr.x0 < wx { Some(Edge::Left) } else if tr.x0 > 1.0 - wx { Some(Edge::Right) } else { None }
        } else if self.mouse { None }
        else if tr.y0 > 1.0 - wy { Some(Edge::Top) } else if tr.y0 < wy { Some(Edge::Bottom) } else { None }
    }

    /// Feed one frame. While fingers rest on the pad, frames must keep coming: holds depend on it.
    pub fn frame(&mut self, contacts: &[Contact], t: f64, mods: Mods, cfg: &Config, edges: &[Control; 4]) -> Vec<Event> {
        let mut out = vec![];
        if contacts.is_empty() {
            match self.state {
                State::Pending { .. } if mods.typing || self.pressed > 1 || self.mouse => self.last_tap = None,
                State::Pending { tr, corner } if t - tr.t0 <= TAP => {
                    let edge = || self.edge_for(&tr, true, cfg).or_else(|| self.edge_for(&tr, false, cfg));
                    if let Some(spot) = corner.map(Spot::Corner).or_else(|| edge().map(Spot::Edge)) {
                        self.tapped = Some((spot, t));
                        match self.last_tap {
                            // Both in one place: an edge is long, and two hands can touch it.
                            Some((s, lt, x, y)) if s == spot && t - lt <= DOUBLE && ((tr.x0 - x) * self.aspect).hypot(tr.y0 - y) < 0.25 => {
                                self.last_tap = None;
                                out.push(Event::DoubleTap(spot));
                            }
                            _ => self.last_tap = Some((spot, t, tr.x0, tr.y0)),
                        }
                    }
                }
                State::Slide { edge, control, vel, tr, .. } => {
                    // A finger that stopped before lifting did not flick.
                    let velocity = if t - tr.t > 0.06 { 0.0 } else { vel };
                    out.push(Event::SlideEnd { edge, control, velocity });
                }
                State::Fan { aim, .. } => out.push(Event::FanClose(aim)),
                _ => {}
            }
            self.state = State::Idle;
            return out;
        }

        // A second finger means scrolling, pinching or typing with a palm down.
        if contacts.len() > 1 {
            self.last_tap = None;
            out = self.cancel();
            self.state = State::Dead;
            return out;
        }
        let c = contacts[0];
        if matches!(self.state, State::Idle) { self.pressed = 0; }
        self.pressed = self.pressed.saturating_add(mods.pressed as u8);

        match self.state {
            State::Dead => {}
            State::Idle => {
                let tr = Track { id: c.id, x0: c.x, y0: c.y, x: c.x, y: c.y, t0: t, t };
                let corner = self.corner_at(c.x, c.y);
                let near = self.edge_for(&tr, true, cfg).is_some() || self.edge_for(&tr, false, cfg).is_some();
                let held = match cfg.require.as_str() { "fn" => mods.function, "alt" => mods.alt, _ => true };
                self.state = if cfg.on && held && (corner.is_some() || near) { State::Pending { tr, corner } } else { State::Dead };
            }
            State::Pending { tr, .. } | State::Slide { tr, .. } | State::Fan { tr, .. } if tr.id != c.id => {
                out = self.cancel();
            }
            State::Pending { mut tr, corner } => {
                let (dx, dy) = ((c.x - tr.x0) * self.aspect, c.y - tr.y0);
                if dx.hypot(dy) > MOVE {
                    let vertical = dy.abs() > dx.abs();
                    let straight = dy.abs().max(dx.abs()) > 1.4 * dy.abs().min(dx.abs());
                    let edge = self.edge_for(&tr, vertical, cfg).filter(|e| straight && edges[e.index()] != Control::None);
                    self.state = match edge {
                        Some(edge) => {
                            let control = edges[edge.index()];
                            out.push(Event::SlideStart { edge, control });
                            (tr.x, tr.y, tr.t) = (c.x, c.y, t);
                            State::Slide { tr, edge, control, acc: 0.0, vel: 0.0, fired: false }
                        }
                        None => State::Dead,
                    };
                } else if corner.is_some() && corner == cfg.fan_corner && t - tr.t0 >= HOLD {
                    self.last_tap = None;
                    out.push(Event::FanOpen(corner.unwrap()));
                    (tr.x0, tr.y0) = (c.x, c.y);
                    self.state = State::Fan { tr, aim: None };
                }
            }
            State::Slide { mut tr, edge, control, mut acc, mut vel, mut fired } => {
                let raw = if edge.vertical() { c.y - tr.y } else { c.x - tr.x };
                if raw != 0.0 {
                    let fine = cfg.precise || (mods.shift && mods.alt);
                    let delta = raw * cfg.speed * if fine { 0.25 } else { 1.0 };
                    let dt = (t - tr.t).max(1e-3) as f32;
                    vel = vel * 0.6 + (delta / dt) * 0.4;
                    (tr.x, tr.y, tr.t) = (c.x, c.y, t);
                    match control.notch() {
                        None => out.push(Event::Move { edge, control, delta }),
                        Some(n) => {
                            acc += delta;
                            while acc.abs() >= n && !(control == Control::Track && fired) {
                                let dir = if acc > 0.0 { 1 } else { -1 };
                                acc -= n * dir as f32;
                                fired = true;
                                out.push(Event::Step { edge, control, dir });
                            }
                        }
                    }
                }
                self.state = State::Slide { tr, edge, control, acc, vel, fired };
            }
            State::Fan { tr, aim } => {
                let (dx, dy) = ((c.x - tr.x0).abs() * self.aspect, (c.y - tr.y0).abs());
                let now = (dx.hypot(dy) > DEAD).then(|| slice(dx, dy, cfg.fan.len(), aim));
                if now != aim { out.push(Event::FanAim(now)); }
                self.state = State::Fan { tr, aim: now };
            }
        }
        out
    }
}

/// Slices split the quarter circle that opens out of the corner, from horizontal to vertical.
/// The current slice is a little sticky, so a finger on a border does not flicker.
pub fn slice(dx: f32, dy: f32, n: usize, current: Option<usize>) -> usize {
    let at = dy.atan2(dx) / std::f32::consts::FRAC_PI_2 * n as f32;
    if let Some(c) = current {
        if at > c as f32 - 0.18 && at < c as f32 + 1.18 { return c.min(n - 1); }
    }
    (at as usize).min(n - 1)
}

/// A hand rests on a mouse all day, so most of its contacts mean nothing. This keeps only the fingers
/// that landed on a side, and forgets the rest for as long as they stay down.
#[derive(Default)]
pub struct Sides { seen: Vec<(i32, bool)>, live: bool }

impl Sides {
    pub const fn new() -> Self { Sides { seen: vec![], live: false } }

    /// The contacts that matter, or None when there is nothing to report.
    pub fn filter(&mut self, contacts: &[Contact]) -> Option<Vec<Contact>> {
        self.seen.retain(|(id, _)| contacts.iter().any(|c| c.id == *id));
        for c in contacts {
            if !self.seen.iter().any(|(id, _)| *id == c.id) { self.seen.push((c.id, c.x < 0.16 || c.x > 0.84)); }
        }
        let out: Vec<Contact> = contacts.iter().filter(|c| self.seen.contains(&(c.id, true))).copied().collect();
        let was = std::mem::replace(&mut self.live, !out.is_empty());
        (was || self.live).then_some(out)
    }
}
