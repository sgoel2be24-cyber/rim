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
    /// What began as a slide was only a finger rolling in a tap. Put things back.
    SlideDrop { control: Control },
    FanOpen(Corner),
    /// The slice the finger points at, or None while it is still in the corner.
    FanAim(Option<usize>),
    FanClose(Option<usize>),
}

const MOVE: f32 = 0.022; // travel before a touch becomes a slide
const CORNER: f32 = 0.16; // corner size, share of height
const TAP: f64 = 0.24;
const DOUBLE: f64 = 0.45; // from the end of one tap to the end of the next
const TAP_EDGE: f32 = 0.13; // a fingertip's middle lands further in than a slide starts, about a centimetre
const TAP_MOVE: f32 = 0.045; // a finger rolls a little as it lands and lifts
const HOLD: f64 = 0.36;
const DEAD: f32 = 0.12; // closer than this points at nothing

#[derive(Clone, Copy, Debug)]
struct Track { id: i32, x0: f32, y0: f32, x: f32, y: f32, t0: f64, t: f64 }

#[derive(Clone, Copy, Debug)]
enum State {
    Idle,
    /// Not ours: wait for every finger to lift.
    Dead,
    Pending { tr: Track, corner: Option<Corner>, slides: bool },
    Slide { tr: Track, edge: Edge, control: Control, acc: f32, vel: f32, fired: bool },
    Fan { tr: Track, aim: Option<usize> },
}

pub struct Engine {
    state: State,
    /// Where and when the last quick tap was.
    last_tap: Option<(Spot, f64, f32, f32)>,
    /// Frames of this touch with the trackpad pressed down. One alone may be the click macOS makes of an earlier tap.
    pressed: u8,
    /// The furthest this touch has been from where it landed, and whether another finger joined.
    far: f32,
    many: bool,
    landed: Option<(f32, f32, f64)>,
    /// What became of the latest short touches near the rim, for the health check.
    pub log: Vec<String>,
    /// The last quick tap in a corner or on an edge, so the app can drop the click macOS makes of it.
    pub tapped: Option<(Spot, f64)>,
    /// Trackpad width divided by height.
    pub aspect: f32,
    /// Frames come from a Magic Mouse: only its two sides count.
    pub mouse: bool,
}

impl Default for Engine {
    fn default() -> Self { Engine { state: State::Idle, last_tap: None, pressed: 0, far: 0.0, many: false, landed: None, log: vec![], tapped: None, aspect: 1.6, mouse: false } }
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

    /// Where a tap counts as being. Wider than where a slide can start.
    fn spot_at(&self, x: f32, y: f32, cfg: &Config) -> Option<Spot> {
        if self.mouse { return None; }
        if let Some(c) = self.corner_at(x, y) { return Some(Spot::Corner(c)); }
        let (w, tall) = (cfg.width.max(TAP_EDGE), y <= cfg.area);
        let wx = w / self.aspect;
        Some(Spot::Edge(if x < wx && tall { Edge::Left } else if x > 1.0 - wx && tall { Edge::Right } else if y > 1.0 - w { Edge::Top } else if y < w { Edge::Bottom } else { return None }))
    }

    /// No finger is down, or one that may be tapping there again. A click made anywhere else is not Rim's.
    pub fn still_at(&self, spot: Spot, cfg: &Config) -> bool {
        match self.state { State::Idle => true, State::Pending { tr, .. } => self.spot_at(tr.x0, tr.y0, cfg) == Some(spot), _ => false }
    }

    /// A short touch has ended. Says what it was taken for.
    fn tap(&mut self, tr: Track, t: f64, mods: Mods, cfg: &Config, out: &mut Vec<Event>) -> &'static str {
        let last = self.last_tap.take().filter(|l| t - l.1 <= DOUBLE);
        let Some(spot) = self.spot_at(tr.x0, tr.y0, cfg) else { return "not on a spot" };
        if mods.typing { return "right after a key"; }
        // With tap to click, the click macOS makes of the first tap can arrive during the second.
        if self.pressed > 1 && last.is_none() { return "pressed down"; }
        if t - tr.t0 > TAP { return "held too long"; }
        self.tapped = Some((spot, t));
        match last {
            // Both in one place: an edge is long, and two hands can touch it.
            Some((s, _, x, y)) if s == spot && ((tr.x0 - x) * self.aspect).hypot(tr.y0 - y) < 0.25 => { out.push(Event::DoubleTap(spot)); "double tap" }
            _ => { self.last_tap = Some((spot, t, tr.x0, tr.y0)); "first tap" }
        }
    }

    /// Feed one frame. While fingers rest on the pad, frames must keep coming: holds depend on it.
    pub fn frame(&mut self, contacts: &[Contact], t: f64, mods: Mods, cfg: &Config, edges: &[Control; 4]) -> Vec<Event> {
        let mut out = vec![];
        if contacts.is_empty() {
            let said = match self.state {
                State::Pending { tr, .. } => self.tap(tr, t, mods, cfg, &mut out),
                State::Slide { edge, control, vel, tr, fired, .. } => {
                    let job = self.spot_at(tr.x0, tr.y0, cfg).is_some_and(|s| cfg.tap(s) != "none");
                    if job && !fired && t - tr.t0 <= TAP && self.far <= TAP_MOVE {
                        out.push(Event::SlideDrop { control });
                        self.tap(tr, t, mods, cfg, &mut out)
                    } else {
                        // A finger that stopped before lifting did not flick.
                        let velocity = if t - tr.t > 0.06 { 0.0 } else { vel };
                        out.push(Event::SlideEnd { edge, control, velocity });
                        "a slide"
                    }
                }
                State::Fan { aim, .. } => { out.push(Event::FanClose(aim)); "the fan" }
                _ if self.many => "more than one finger",
                _ if self.far > MOVE => "moved too far",
                _ => "not on a spot",
            };
            if let Some((x, y, t0)) = self.landed.take() {
                let near = x.min(1.0 - x) * self.aspect < 0.25 || y.min(1.0 - y) < 0.25;
                if near && t - t0 < 0.6 {
                    if self.log.len() >= 12 { self.log.remove(0); }
                    self.log.push(format!("{x:.3} {y:.3}, {:.0} ms, moved {:.3}, pressed {}: {said}", (t - t0) * 1000.0, self.far, self.pressed));
                }
            }
            self.state = State::Idle;
            return out;
        }

        // A second finger means scrolling, pinching or typing with a palm down.
        if contacts.len() > 1 {
            self.last_tap = None;
            self.many = true;
            if self.landed.is_none() { self.landed = Some((contacts[0].x, contacts[0].y, t)); }
            out = self.cancel();
            self.state = State::Dead;
            return out;
        }
        let c = contacts[0];
        if matches!(self.state, State::Idle) { (self.pressed, self.far, self.many, self.landed) = (0, 0.0, false, Some((c.x, c.y, t))); }
        if let Some((x, y, _)) = self.landed { self.far = self.far.max(((c.x - x) * self.aspect).hypot(c.y - y)); }
        self.pressed = self.pressed.saturating_add(mods.pressed as u8);

        match self.state {
            State::Dead => {}
            State::Idle => {
                let tr = Track { id: c.id, x0: c.x, y0: c.y, x: c.x, y: c.y, t0: t, t };
                let corner = self.corner_at(c.x, c.y);
                let near = self.edge_for(&tr, true, cfg).is_some() || self.edge_for(&tr, false, cfg).is_some();
                let held = match cfg.require.as_str() { "fn" => mods.function, "alt" => mods.alt, _ => true };
                let job = self.spot_at(c.x, c.y, cfg).is_some_and(|s| cfg.tap(s) != "none");
                self.state = if cfg.on && held && (corner.is_some() || near || job) { State::Pending { tr, corner, slides: true } } else { State::Dead };
            }
            State::Pending { tr, .. } | State::Slide { tr, .. } | State::Fan { tr, .. } if tr.id != c.id => {
                out = self.cancel();
            }
            State::Pending { mut tr, corner, slides } => {
                let (dx, dy) = ((c.x - tr.x0) * self.aspect, c.y - tr.y0);
                if !slides { if self.far > TAP_MOVE { self.state = State::Dead; } }
                else if dx.hypot(dy) > MOVE {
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
                        // Not a slide, but maybe still a tap.
                        None => State::Pending { tr, corner, slides: false },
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
