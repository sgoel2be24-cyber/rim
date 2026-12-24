//! The browser demo's bridge: JSON in, JSON out, with a pretend Mac behind it.
//! Single-threaded by nature, so one global state behind a thread local is enough.
use rim_core::config::{FULL, SLOTS};
use rim_core::{Config, Contact, Control, Controller, Mods, Platform, Taps};
use serde_json::{json, Value};
use std::cell::RefCell;

struct Mac { levels: [f32; 6], saved: [f32; 4], on: Vec<String>, slot: usize, output: usize, out: Vec<Value> }

const OUTPUTS: [&str; 3] = ["Mac speakers", "Headphones", "Living room"];

fn slot(c: Control) -> Option<usize> {
    match c { Control::Volume => Some(0), Control::Brightness => Some(1), Control::Keylight => Some(2), Control::Mic => Some(3), Control::Warmth => Some(4), Control::Dim => Some(5), _ => None }
}

impl Platform for Mac {
    fn get(&mut self, c: Control) -> Option<f32> { slot(c).map(|i| self.levels[i]) }
    fn set(&mut self, c: Control, v: f32) { if let Some(i) = slot(c) { self.levels[i] = v; } }
    fn step(&mut self, c: Control, dir: i32) { self.out.push(json!({"t": "step", "control": c, "dir": dir})); }
    fn window_slot(&mut self) -> Option<usize> { Some(self.slot) }
    fn window(&mut self, slot: Option<usize>) -> bool {
        self.slot = slot.unwrap_or(FULL);
        self.out.push(json!({"t": "window", "slot": slot.map(|i| SLOTS[i])}));
        true
    }
    fn output(&mut self, dir: i32) -> Option<String> { self.output = (self.output as i32 + dir).rem_euclid(3) as usize; Some(OUTPUTS[self.output].into()) }
    fn icon(&mut self, c: Control) -> Option<&'static str> { (c == Control::Volume && self.output == 1).then_some("headphones") }
    fn scroll(&mut self, amount: f32) { self.out.push(json!({"t": "scroll", "amount": amount})); }
    fn action(&mut self, id: &str) -> Option<String> {
        if let Some(i) = ["mute", "", "", "mic"].iter().position(|x| *x == id) {
            let quiet = self.levels[i] > 0.0;
            if quiet { self.saved[i] = self.levels[i]; }
            self.levels[i] = if quiet { 0.0 } else { self.saved[i] };
            return Some(match (id, quiet) { ("mute", true) => "Muted", ("mute", _) => "Sound on", (_, true) => "Mic off", _ => "Mic on" }.into());
        }
        if id == "output" { return self.output(1); }
        let on = match self.on.iter().position(|x| x == id) { Some(i) => { self.on.remove(i); false } None => { self.on.push(id.into()); true } };
        self.out.push(json!({"t": "action", "id": id, "on": on}));
        Some(match id {
            "dark" => if on { "Light" } else { "Dark" }, // the demo's desktop starts dark
            "awake" => if on { "Staying awake" } else { "Can sleep again" },
            "play" => "Play or pause", "next" => "Next", "previous" => "Previous", "lock" => "Locked", "screenshot" => "Screenshot",
            "screenoff" => "Screen off", "emoji" => "Emoji", "middle" => "Middle click", "copy" => "Copied", "paste" => "Pasted", "reopen" => "Tab reopened", "spotlight" => "Spotlight", "mission" => "Mission Control", "desktop" => "Desktop",
            _ => id.split_once(':').map_or(id, |p| p.1),
        }.into())
    }
    fn haptic(&mut self, s: u8) { self.out.push(json!({"t": "haptic", "strength": s})); }
    fn hud(&mut self, msg: Value) { self.out.push(json!({"t": "hud", "msg": msg})); }
    fn pointer(&mut self, held: bool) { self.out.push(json!({"t": "pointer", "held": held})); }
    fn status(&mut self, text: &str) { self.out.push(json!({"t": "status", "text": text})); }
    fn chime(&mut self) { self.out.push(json!({"t": "chime"})); }
}

struct Demo { taps: Taps, c: Controller, mac: Mac, buf: Vec<u8> }

thread_local! {
    static DEMO: RefCell<Demo> = RefCell::new(Demo {
        taps: Taps::new(),
        c: Controller::new(Config::default()),
        mac: Mac { levels: [0.48, 0.85, 0.35, 0.8, 0.0, 1.0], saved: [0.5; 4], on: vec![], slot: FULL, output: 0, out: vec![] },
        buf: vec![],
    });
}

#[no_mangle] pub extern "C" fn alloc(n: usize) -> *mut u8 {
    DEMO.with_borrow_mut(|d| { d.buf = vec![0; n]; d.buf.as_mut_ptr() })
}
#[no_mangle] pub extern "C" fn ptr() -> *const u8 { DEMO.with_borrow(|d| d.buf.as_ptr()) }

/// Takes the message written into the buffer from `alloc`; leaves the reply there and returns its length.
#[no_mangle] pub extern "C" fn call() -> usize {
    DEMO.with_borrow_mut(|d| {
        let m: Value = serde_json::from_slice(&d.buf).unwrap_or(Value::Null);
        let t = m["time"].as_f64().unwrap_or(0.0);
        let Demo { c, mac, taps, .. } = d;
        match m["op"].as_str().unwrap_or("") {
            "frame" => {
                let pts: Vec<Contact> = m["pts"].as_array().into_iter().flatten().map(|p| Contact {
                    id: p[0].as_i64().unwrap_or(0) as i32, x: p[1].as_f64().unwrap_or(0.0) as f32, y: p[2].as_f64().unwrap_or(0.0) as f32,
                }).collect();
                let mods = Mods { alt: m["alt"].as_bool().unwrap_or(false), shift: m["shift"].as_bool().unwrap_or(false), function: m["alt"].as_bool().unwrap_or(false), typing: false };
                c.frame(&pts, t, mods, mac);
                if let Some(n) = taps.frame(&pts, t, 1.6) { c.fingers(n, t, mods, mac); }
            }
            "tick" => c.tick(t, mac),
            "run" => c.run(m["id"].as_str().unwrap_or(""), t, mac),
            "app" => c.set_app(m["app"].as_str().unwrap_or("")),
            "scene" => c.save_scene(m["name"].as_str().unwrap_or(""), mac),
            "level" => if let Ok(c) = serde_json::from_value::<Control>(m["control"].clone()) { mac.set(c, m["value"].as_f64().unwrap_or(0.0) as f32); },
            "config" => if let Ok(cfg) = serde_json::from_value::<Config>(m["config"].clone()) { c.cancel(t, mac); c.cfg = cfg.sane(); },
            _ => {}
        }
        let l = mac.levels;
        let r = json!({"events": std::mem::take(&mut mac.out), "levels": {"volume": l[0], "brightness": l[1], "keylight": l[2], "mic": l[3], "warmth": l[4], "dim": l[5]},
            "config": c.cfg, "layer": c.layer(), "timer": c.timer_left(t), "busy": c.busy()});
        d.buf = serde_json::to_vec(&r).unwrap_or_default();
        d.buf.len()
    })
}
