//! Decides what each gesture does. All side effects go through [`Platform`].
use crate::config::{Config, Control, Corner, Edge, Scene, FULL, SLOTS};
use crate::engine::{Contact, Engine, Event, Mods};
use serde_json::{json, Value};

pub trait Platform {
    /// Current level, or None if this Mac does not have it.
    fn get(&mut self, c: Control) -> Option<f32>;
    fn set(&mut self, c: Control, v: f32);
    /// One notch of tabs, undo, zoom and the like.
    fn step(&mut self, c: Control, dir: i32);
    /// The finger lifted after a slide, for controls that hold something down meanwhile.
    fn end(&mut self, _c: Control) {}
    /// Where the front window is now, as an index into [`SLOTS`], remembering its exact frame. None if there is none to move.
    fn window_slot(&mut self) -> Option<usize> { None }
    /// Move that window to a slot, or with None back to where the slide found it.
    fn window(&mut self, _slot: Option<usize>) -> bool { false }
    /// Play sound through the next device along. Returns its name, or None if there is no other.
    fn output(&mut self, _dir: i32) -> Option<String> { None }
    /// A better icon for a level right now, such as headphones for the volume.
    fn icon(&mut self, _c: Control) -> Option<&'static str> { None }
    fn scroll(&mut self, amount: f32);
    /// Actions the controller does not handle itself. Returns text for the HUD, or None on failure.
    fn action(&mut self, id: &str) -> Option<String>;
    fn haptic(&mut self, strength: u8);
    fn hud(&mut self, msg: Value);
    fn pointer(&mut self, held: bool);
    /// Menu bar text beside the icon.
    fn status(&mut self, text: &str);
    fn chime(&mut self);
}

const TIMER_MAX: f32 = 90.0;
const HUD_FOR: f64 = 0.9;
const SCENE_FOR: f64 = 0.45;

struct Fade { control: Control, from: f32, to: f32, t0: f64 }
struct Slide {
    edge: Edge,
    control: Control,
    value: f32,
    mark: i32,
    /// How far the finger has gone on past the end.
    past: f32,
    icon: Option<&'static str>,
}

pub struct Controller {
    pub cfg: Config,
    pub engine: Engine,
    app: String,
    slide: Option<Slide>,
    /// The level before the last slide, for snap back.
    before: Option<(Control, f32)>,
    /// The window's slot during a slide, and whether snap back should put it back.
    window_at: usize,
    window_moved: bool,
    fades: Vec<Fade>,
    glide: f32,
    last_tick: f64,
    pub timer_ends: Option<f64>,
    status: String,
    hud_until: Option<f64>,
    fan_open: bool,
    scene_at: usize,
    /// Taps still being counted: where, how many, and when the last one ended.
    count: Option<(Spot, usize, f64)>,
}

/// Somewhere that can be tapped more than once.
#[derive(Clone, Copy, PartialEq)]
enum Spot { Corner(Corner), Fingers(u8) }

const AGAIN: f64 = 0.42; // longest wait for the next tap

impl Controller {
    pub fn new(cfg: Config) -> Self {
        Controller {
            cfg: cfg.sane(), engine: Engine::default(), app: String::new(), slide: None, before: None, window_at: FULL, window_moved: false, fades: vec![],
            glide: 0.0, last_tick: 0.0, timer_ends: None, status: String::new(), hud_until: None, fan_open: false, scene_at: 0, count: None,
        }
    }

    pub fn set_app(&mut self, bundle: &str) { if self.app != bundle { self.app = bundle.into(); } }
    pub fn layer(&self) -> usize { self.cfg.layer_for(&self.app) }
    pub fn sliding(&self) -> bool { self.engine.sliding() }
    pub fn fading(&self) -> bool { !self.fades.is_empty() }
    /// What the slide in progress is changing, and to what. Minutes for the timer.
    pub fn live(&self) -> Option<(Control, f32)> {
        self.slide.as_ref().filter(|s| s.control.is_level() || s.control == Control::Timer).map(|s| (s.control, s.value))
    }

    /// True while something is animating and `tick` should run at screen rate.
    pub fn busy(&self) -> bool { !self.fades.is_empty() || self.glide != 0.0 || self.hud_until.is_some() || self.count.is_some() }

    pub fn frame(&mut self, contacts: &[Contact], t: f64, mods: Mods, p: &mut dyn Platform) {
        if !contacts.is_empty() { self.glide = 0.0; }
        let edges = self.cfg.layers[self.layer()].edges;
        for e in self.engine.frame(contacts, t, mods, &self.cfg, &edges) { self.handle(e, t, p); }
    }

    /// Trackpad unplugged, Mac asleep, or settings changed mid-gesture.
    pub fn cancel(&mut self, t: f64, p: &mut dyn Platform) {
        for e in self.engine.cancel() { self.handle(e, t, p); }
        self.glide = 0.0;
    }

    /// True right after a tap in a corner that has a job: that tap was for Rim, not for whatever is under the pointer.
    pub fn owns_click(&self, t: f64) -> bool {
        self.cfg.on && self.engine.tapped.is_some_and(|(c, at)| t - at < 0.45 && (self.cfg.corners[c as usize] != "none" || self.cfg.corners3[c as usize] != "none"))
    }

    /// A quick tap with three or four fingers, anywhere on the trackpad. See [`Taps`](crate::Taps).
    pub fn fingers(&mut self, n: u8, t: f64, mods: Mods, p: &mut dyn Platform) {
        if mods.allow(&self.cfg) { self.tapped(Spot::Fingers(n), t, p); } else { self.count = None; }
    }

    fn job(&self, spot: Spot, times: usize) -> Option<&String> {
        match (spot, times) {
            (Spot::Corner(c), 2) => self.cfg.corners.get(c as usize),
            (Spot::Corner(c), 3) => self.cfg.corners3.get(c as usize),
            (Spot::Fingers(3), 1..=3) => self.cfg.taps.get(times - 1),
            (Spot::Fingers(4), 1..=2) => self.cfg.taps.get(times + 2),
            _ => None,
        }.filter(|id| *id != "none" && !id.is_empty())
    }

    /// Waits for another tap only where one more would mean something else. Everything else answers at once.
    fn tapped(&mut self, spot: Spot, t: f64, p: &mut dyn Platform) {
        let n = match self.count { Some((s, n, last)) if s == spot && t - last <= AGAIN => n + 1, _ => 1 };
        self.count = Some((spot, n, t));
        if !(n + 1..=3).any(|more| self.job(spot, more).is_some()) { self.settle(t, p); }
    }
    fn settle(&mut self, t: f64, p: &mut dyn Platform) {
        let Some((spot, n, _)) = self.count.take() else { return };
        if let Some(id) = self.job(spot, n).cloned() { self.run(&id, t, p); }
    }

    fn handle(&mut self, e: Event, t: f64, p: &mut dyn Platform) {
        match e {
            Event::SlideStart { edge, control } => {
                self.count = None;
                self.fades.retain(|f| f.control != control);
                let value = match control {
                    Control::Timer => self.timer_left(t) as f32 / 60.0,
                    c if c.is_level() => match p.get(c) {
                        Some(v) => { self.before = Some((c, v)); v }
                        None => { self.toast(p, t, icon(c), "Not available on this Mac"); return; }
                    },
                    Control::Window => match p.window_slot() {
                        Some(i) => { self.window_at = i; 0.0 }
                        None => { self.toast(p, t, "window", "No window to move"); return; }
                    },
                    _ => 0.0,
                };
                if control.is_level() { self.window_moved = false; }
                let icon = if control.is_level() { p.icon(control) } else { None };
                self.slide = Some(Slide { edge, control, value, mark: mark(control, value, self.fine()), past: 0.0, icon });
                if self.cfg.hold_pointer { p.pointer(true); }
                self.show_slide(p, t);
            }
            Event::Move { delta, .. } => {
                let fine = self.fine();
                let Some(s) = &mut self.slide else { return };
                let (scale, top) = match s.control {
                    Control::Scroll => { p.scroll(if s.edge.vertical() { delta } else { -delta }); return; }
                    Control::Timer => (TIMER_MAX * 0.6, TIMER_MAX),
                    _ => (1.0, 1.0),
                };
                let (was, asked) = (s.value, s.value + delta * scale);
                s.value = asked.clamp(0.0, top);
                // Turning back lets go of the end at once: the level never waits for the stretch.
                let over = (asked - s.value) / scale;
                s.past = if over == 0.0 { 0.0 } else { (s.past + over).clamp(-1.0, 1.0) };
                if s.value != was && s.control.is_level() { p.set(s.control, s.value); }
                let m = mark(s.control, s.value, fine);
                if s.value != was && (s.value == 0.0 || s.value == top) { s.mark = m; self.bump(p); }
                else if m != s.mark { s.mark = m; self.tap(p); }
                self.show_slide(p, t);
            }
            Event::Step { edge, control, dir } => {
                if self.slide.is_none() { return; }
                if control == Control::Window {
                    let to = (self.window_at as i32 + dir).clamp(0, SLOTS.len() as i32 - 1) as usize;
                    if to == self.window_at || !p.window(Some(to)) { return; }
                    self.window_at = to;
                    self.window_moved = true;
                    self.tap(p);
                    self.show(p, t, json!({"kind": "window", "slot": to, "x": SLOTS[to].0, "w": SLOTS[to].1}));
                    return;
                }
                if control == Control::Output {
                    match p.output(dir) {
                        Some(name) => { self.tap(p); self.show(p, t, json!({"kind": "step", "control": control, "dir": dir, "text": name})); }
                        None => self.toast(p, t, "output", "No other output"),
                    }
                    return;
                }
                p.step(control, dir);
                self.tap(p);
                self.show(p, t, json!({"kind": "step", "edge": edge, "control": control, "dir": dir}));
            }
            Event::SlideEnd { control, velocity, .. } => {
                if self.cfg.hold_pointer { p.pointer(false); }
                if self.slide.as_ref().is_some_and(|s| s.past != 0.0) {
                    if let Some(s) = &mut self.slide { s.past = 0.0; }
                    self.show_slide(p, t);
                }
                let Some(s) = self.slide.take() else { return };
                p.end(control);
                match control {
                    Control::Scroll if self.cfg.glide && velocity.abs() > 0.8 => {
                        self.glide = if s.edge.vertical() { velocity } else { -velocity };
                        self.last_tick = t;
                    }
                    Control::Timer => {
                        let minutes = s.value.round();
                        self.timer_ends = (minutes >= 1.0).then(|| t + minutes as f64 * 60.0);
                        self.tick_timer(t, p);
                    }
                    _ => {}
                }
            }
            Event::CornerTap(c) => self.tapped(Spot::Corner(c), t, p),
            Event::FanOpen(c) => {
                self.count = None;
                self.fan_open = true;
                if self.cfg.hold_pointer { p.pointer(true); }
                self.tap(p);
                self.fan(p, c, None);
            }
            Event::FanAim(i) => {
                self.tap(p);
                if let Some(c) = self.cfg.fan_corner { self.fan(p, c, i); }
            }
            Event::FanClose(i) => {
                self.fan_open = false;
                if self.cfg.hold_pointer { p.pointer(false); }
                self.hud_until = None;
                p.hud(json!({"kind": "hide"}));
                if let Some(id) = i.and_then(|i| self.cfg.fan.get(i)).cloned() { self.run(&id, t, p); }
            }
        }
    }

    pub fn run(&mut self, id: &str, t: f64, p: &mut dyn Platform) {
        if id == "none" || id.is_empty() { return; }
        self.tap(p);
        match id {
            "snapback" if self.window_moved => {
                self.window_moved = false;
                let ok = p.window(None);
                self.toast(p, t, "snapback", if ok { "Window put back" } else { "That didn't work" });
            }
            "snapback" => match self.before.take() {
                Some((c, v)) => {
                    if let Some(now) = p.get(c) { self.before = Some((c, now)); }
                    self.fade(c, v, t, p);
                    self.show(p, t, json!({"kind": "level", "edge": self.edge_of(c), "control": c, "value": v}));
                }
                None => self.toast(p, t, "snapback", "Nothing to go back to"),
            },
            "timer" => {
                if self.timer_ends.take().is_none() { self.timer_ends = Some(t + 25.0 * 60.0); }
                let on = self.timer_ends.is_some();
                self.tick_timer(t, p);
                self.toast(p, t, "timer", if on { "25 minutes" } else { "Timer off" });
            }
            "scene" => {
                if self.cfg.scenes.is_empty() { return self.toast(p, t, "scene", "No scenes yet"); }
                let i = self.scene_at % self.cfg.scenes.len();
                self.scene_at = i + 1;
                let s = self.cfg.scenes[i].clone();
                self.apply(&s, t, p);
            }
            _ => match id.strip_prefix("scene:") {
                Some(name) => {
                    if let Some(i) = self.cfg.scenes.iter().position(|s| s.name == name) {
                        self.scene_at = i + 1;
                        let s = self.cfg.scenes[i].clone();
                        self.apply(&s, t, p);
                    }
                }
                None => {
                    let text = p.action(id);
                    if id == "middle" && text.is_some() { return; } // the click speaks for itself
                    let icon = id.split(':').next().unwrap_or(id).to_string();
                    self.toast(p, t, &icon, text.as_deref().unwrap_or("That didn't work"));
                }
            },
        }
    }

    fn apply(&mut self, s: &Scene, t: f64, p: &mut dyn Platform) {
        for (c, v) in [(Control::Volume, s.volume), (Control::Brightness, s.brightness), (Control::Keylight, s.keylight), (Control::Warmth, s.warmth)] {
            if let Some(v) = v { self.fade(c, v, t, p); }
        }
        self.toast(p, t, "scene", &s.name);
    }

    /// Save the Mac's levels right now as a scene, replacing one of the same name.
    pub fn save_scene(&mut self, name: &str, p: &mut dyn Platform) {
        let name = name.trim();
        if name.is_empty() { return; }
        let s = Scene { name: name.into(), volume: p.get(Control::Volume), brightness: p.get(Control::Brightness), keylight: p.get(Control::Keylight), warmth: p.get(Control::Warmth) };
        match self.cfg.scenes.iter_mut().find(|x| x.name == name) { Some(x) => *x = s, None => self.cfg.scenes.push(s) }
    }

    fn fade(&mut self, control: Control, to: f32, t: f64, p: &mut dyn Platform) {
        self.fades.retain(|f| f.control != control);
        if let Some(from) = p.get(control) { self.fades.push(Fade { control, from, to, t0: t }); }
    }

    /// Run at screen rate while [`busy`](Self::busy), and about once a second otherwise.
    pub fn tick(&mut self, t: f64, p: &mut dyn Platform) {
        self.fades.retain(|f| {
            let k = (((t - f.t0) / SCENE_FOR) as f32).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - k).powi(3);
            p.set(f.control, f.from + (f.to - f.from) * ease);
            k < 1.0
        });
        if self.glide != 0.0 {
            let dt = (t - self.last_tick).clamp(0.0, 0.1) as f32;
            p.scroll(self.glide * dt);
            self.glide *= (-3.2 * dt).exp();
            if self.glide.abs() < 0.05 { self.glide = 0.0; }
        }
        self.last_tick = t;
        if self.count.is_some_and(|(_, _, last)| t - last > AGAIN) { self.settle(t, p); }
        if self.hud_until.is_some_and(|u| t >= u) && !self.sliding() {
            self.hud_until = None;
            p.hud(json!({"kind": "hide"}));
        }
        self.tick_timer(t, p);
    }

    pub fn timer_left(&self, t: f64) -> f64 { self.timer_ends.map_or(0.0, |e| (e - t).max(0.0)) }

    fn tick_timer(&mut self, t: f64, p: &mut dyn Platform) {
        if self.timer_ends.is_some_and(|e| t >= e) {
            self.timer_ends = None;
            p.chime();
            self.toast(p, t, "timer", "Time's up");
            self.hud_until = Some(t + 4.0);
        }
        let left = self.timer_left(t);
        let text = if left > 60.0 { format!("{}m", (left / 60.0).ceil()) } else if left > 0.0 { format!("{}s", left.ceil()) } else { String::new() };
        if text != self.status { p.status(&text); self.status = text; }
    }

    fn fine(&self) -> bool { self.cfg.precise }
    /// The end of the travel, a little firmer than a tick.
    fn bump(&self, p: &mut dyn Platform) { if self.cfg.haptics > 0 { p.haptic((self.cfg.haptics + 1).min(3)); } }
    fn tap(&self, p: &mut dyn Platform) { if self.cfg.haptics > 0 { p.haptic(self.cfg.haptics); } }

    fn edge_of(&self, c: Control) -> Edge {
        let edges = self.cfg.layers[self.layer()].edges;
        [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom].into_iter().find(|e| edges[e.index()] == c).unwrap_or(Edge::Right)
    }

    fn show_slide(&mut self, p: &mut dyn Platform, t: f64) {
        let Some(s) = &self.slide else { return };
        let push = s.past / (s.past.abs() + 0.2);
        let msg = match s.control {
            Control::Timer => json!({"kind": "level", "edge": s.edge, "control": s.control, "value": s.value / TIMER_MAX, "push": push, "minutes": s.value.round()}),
            c if c.is_level() => json!({"kind": "level", "edge": s.edge, "control": c, "value": s.value, "push": push, "icon": s.icon}),
            _ => return,
        };
        self.show(p, t, msg);
    }

    fn show(&mut self, p: &mut dyn Platform, t: f64, msg: Value) {
        if !self.cfg.hud || self.fan_open { return; }
        self.hud_until = Some(t + HUD_FOR);
        p.hud(msg);
    }

    fn toast(&mut self, p: &mut dyn Platform, t: f64, icon: &str, text: &str) {
        self.show(p, t, json!({"kind": "toast", "icon": icon, "text": text}));
        if self.hud_until.is_some() { self.hud_until = Some(t + 1.3); }
    }

    /// The fan always draws, even with the HUD off: you cannot aim at something you cannot see.
    fn fan(&self, p: &mut dyn Platform, corner: Corner, aim: Option<usize>) {
        p.hud(json!({"kind": "fan", "corner": corner, "items": self.cfg.fan, "aim": aim}));
    }
}

fn icon(c: Control) -> &'static str {
    match c { Control::Volume => "volume", Control::Brightness => "brightness", Control::Keylight => "keylight", Control::Mic => "mic", Control::Warmth => "warmth", Control::Dim => "dim", _ => "none" }
}

/// Which haptic notch a value sits in.
fn mark(c: Control, v: f32, fine: bool) -> i32 {
    match c {
        Control::Timer => v.round() as i32,
        _ => (v * if fine { 64.0 } else { 16.0 }).round() as i32,
    }
}
