use rim_core::{config::*, *};
use serde_json::Value;

#[derive(Default)]
struct Fake { vol: f32, bright: f32, no_keys: bool, steps: Vec<(Control, i32)>, scrolled: f32, actions: Vec<String>, taps: usize, hud: Vec<Value>, held: Vec<bool>, status: String, chimes: usize, no_window: bool, slots: Vec<Option<usize>>, ended: Vec<Control>, outputs: Vec<&'static str>, strong: usize }

impl Platform for Fake {
    fn get(&mut self, c: Control) -> Option<f32> {
        match c { Control::Volume => Some(self.vol), Control::Brightness => Some(self.bright), Control::Keylight if self.no_keys => None, _ => Some(0.0) }
    }
    fn set(&mut self, c: Control, v: f32) { match c { Control::Volume => self.vol = v, Control::Brightness => self.bright = v, _ => {} } }
    fn step(&mut self, c: Control, d: i32) { self.steps.push((c, d)) }
    fn scroll(&mut self, a: f32) { self.scrolled += a }
    fn action(&mut self, id: &str) -> Option<String> { self.actions.push(id.into()); Some(id.into()) }
    fn haptic(&mut self, s: u8) { self.taps += 1; if s > 2 { self.strong += 1 } }
    fn output(&mut self, d: i32) -> Option<String> { if self.outputs.is_empty() { return None; } if d > 0 { self.outputs.rotate_left(1) } else { self.outputs.rotate_right(1) } Some(self.outputs[0].into()) }
    fn icon(&mut self, c: Control) -> Option<&'static str> { (c == Control::Volume).then_some("headphones") }
    fn hud(&mut self, m: Value) { self.hud.push(m) }
    fn pointer(&mut self, h: bool) { self.held.push(h) }
    fn status(&mut self, s: &str) { self.status = s.into() }
    fn chime(&mut self) { self.chimes += 1 }
    fn end(&mut self, c: Control) { self.ended.push(c) }
    fn window_slot(&mut self) -> Option<usize> { (!self.no_window).then_some(FULL) }
    fn window(&mut self, s: Option<usize>) -> bool { self.slots.push(s); true }
}

struct Rig { c: Controller, p: Fake, t: f64, m: Mods }
impl Rig {
    fn new() -> Self { Self::with(|_| {}) }
    fn with(f: impl FnOnce(&mut Config)) -> Self {
        let mut cfg = Config { speed: 1.0, ..Config::default() };
        f(&mut cfg);
        Rig { c: Controller::new(cfg), p: Fake { vol: 0.5, bright: 0.5, ..Fake::default() }, t: 100.0, m: Mods::default() }
    }
    fn touch(&mut self, pts: &[(f32, f32)]) {
        self.t += 0.01;
        let c: Vec<_> = pts.iter().enumerate().map(|(i, p)| Contact { id: i as i32, x: p.0, y: p.1 }).collect();
        self.c.frame(&c, self.t, self.m, &mut self.p);
    }
    fn drag(&mut self, a: (f32, f32), b: (f32, f32)) {
        for i in 0..=50 { let k = i as f32 / 50.0; self.touch(&[(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)]); }
    }
    fn lift(&mut self) { self.touch(&[]); }
    fn slide(&mut self, a: (f32, f32), b: (f32, f32)) { self.drag(a, b); self.lift(); }
    fn tap(&mut self, x: f32, y: f32) { for _ in 0..5 { self.touch(&[(x, y)]); } self.lift(); }
    fn wait(&mut self, s: f64) { let end = self.t + s; while self.t < end { self.t += 1.0 / 60.0; self.c.tick(self.t, &mut self.p); } }
}
const R: f32 = 0.98;

#[test] fn right_edge_is_volume() {
    let mut r = Rig::new();
    r.slide((R, 0.3), (R, 0.6));
    assert!((r.p.vol - 0.78).abs() < 0.03, "{}", r.p.vol);
    assert_eq!(r.p.bright, 0.5);
    assert_eq!(r.p.held, [true, false]);
    assert!((3..=6).contains(&r.p.taps), "{}", r.p.taps);
}
#[test] fn stops_at_the_ends() {
    let mut r = Rig::new();
    r.slide((R, 0.05), (R, 0.98)); assert_eq!(r.p.vol, 1.0);
    r.slide((R, 0.98), (R, 0.0)); r.slide((R, 0.9), (R, 0.1)); assert_eq!(r.p.vol, 0.0);
}
#[test] fn middle_and_inward_moves_are_ignored() {
    let mut r = Rig::new();
    r.slide((0.5, 0.3), (0.5, 0.8)); r.slide((R, 0.5), (0.6, 0.5)); r.slide((0.8, 0.5), (R, 0.5));
    assert_eq!((r.p.vol, r.p.bright), (0.5, 0.5));
    assert!(r.p.held.is_empty());
}
#[test] fn slide_may_wander_off_the_strip() {
    let mut r = Rig::new();
    r.drag((R, 0.3), (R, 0.5)); r.drag((0.85, 0.5), (0.85, 0.6)); r.lift();
    assert!(r.p.vol > 0.7);
}
#[test] fn second_finger_cancels_and_frees_the_pointer() {
    let mut r = Rig::new();
    r.drag((R, 0.3), (R, 0.4)); let v = r.p.vol;
    r.touch(&[(R, 0.4), (0.5, 0.5)]); r.touch(&[(R, 0.7)]); r.lift();
    assert_eq!(r.p.vol, v); assert_eq!(r.p.held, [true, false]);
}
#[test] fn fine_is_a_quarter() {
    let mut r = Rig::new(); r.m = Mods { shift: true, alt: true, ..Mods::default() };
    r.slide((R, 0.2), (R, 0.6)); assert!((r.p.vol - 0.6).abs() < 0.02, "{}", r.p.vol);
}
#[test] fn needs_the_key_when_asked() {
    let mut r = Rig::with(|c| c.require = "fn".into());
    r.slide((R, 0.3), (R, 0.6)); assert_eq!(r.p.vol, 0.5);
    r.m.function = true; r.slide((R, 0.3), (R, 0.6)); assert!(r.p.vol > 0.7);
}
#[test] fn area_limits_where_slides_start() {
    let mut r = Rig::with(|c| c.area = 0.5);
    r.slide((R, 0.8), (R, 0.6)); assert_eq!(r.p.vol, 0.5);
    r.slide((R, 0.3), (R, 0.6)); assert!(r.p.vol > 0.7);
}
#[test] fn off_means_off() {
    let mut r = Rig::with(|c| c.on = false);
    r.slide((R, 0.3), (R, 0.6)); assert_eq!(r.p.vol, 0.5);
}
#[test] fn slide_can_start_in_a_corner() {
    let mut r = Rig::new(); r.slide((R, 0.97), (R, 0.6)); assert!(r.p.vol < 0.25, "{}", r.p.vol);
}
#[test] fn track_skips_once_per_swipe() {
    let mut r = Rig::new(); r.slide((0.2, 0.03), (0.9, 0.03));
    assert_eq!(r.p.steps, [(Control::Track, 1)]);
    r.slide((0.8, 0.03), (0.3, 0.03)); assert_eq!(r.p.steps[1..], [(Control::Track, -1)]);
}
#[test] fn app_layer_takes_over() {
    let mut r = Rig::with(|c| c.layers.push(Layer { app: "com.figma.Desktop".into(), name: "Figma".into(), edges: [Control::None, Control::Undo, Control::Tabs, Control::None] }));
    r.c.set_app("com.figma.Desktop"); r.slide((R, 0.8), (R, 0.5));
    assert_eq!(r.p.vol, 0.5); assert!(r.p.steps.len() == 3 && r.p.steps.iter().all(|s| *s == (Control::Undo, -1)));
    r.c.set_app("com.apple.Safari"); r.slide((R, 0.3), (R, 0.6)); assert!(r.p.vol > 0.7);
}
#[test] fn corner_needs_two_taps() {
    let mut r = Rig::new(); r.tap(0.97, 0.95); assert!(r.p.actions.is_empty());
    r.tap(0.97, 0.95); assert_eq!(r.p.actions, ["mute"]);
    r.tap(0.97, 0.95); assert_eq!(r.p.actions.len(), 1);
    r.t += 1.0; r.tap(0.97, 0.95); assert_eq!(r.p.actions.len(), 1);
}
#[test] fn fan_reaches_every_slice_and_cancels_in_the_corner() {
    let n = Config::default().fan.len();
    for i in 0..n {
        let mut r = Rig::new();
        for _ in 0..45 { r.touch(&[(0.03, 0.95)]); }
        assert_eq!(r.p.hud.last().unwrap()["kind"], "fan");
        let a = (i as f32 + 0.5) / n as f32 * std::f32::consts::FRAC_PI_2;
        r.slide((0.03, 0.95), (0.03 + 0.5 * a.cos() / 1.6, 0.95 - 0.5 * a.sin()));
        if i == 1 { assert!(r.p.actions.is_empty(), "snap back is handled inside"); } else { assert_eq!(r.p.actions, [Config::default().fan[i].clone()]); }
    }
    let mut r = Rig::new();
    for _ in 0..45 { r.touch(&[(0.03, 0.95)]); }
    r.lift(); assert!(r.p.actions.is_empty()); assert_eq!(r.p.hud.last().unwrap()["kind"], "hide"); assert_eq!(r.p.held, [true, false]);
}
#[test] fn snap_back_swaps_two_levels() {
    let mut r = Rig::new(); r.slide((R, 0.3), (R, 0.6)); let loud = r.p.vol;
    r.c.run("snapback", r.t, &mut r.p); r.wait(1.0); assert!((r.p.vol - 0.5).abs() < 1e-4);
    r.c.run("snapback", r.t, &mut r.p); r.wait(1.0); assert!((r.p.vol - loud).abs() < 1e-4);
}
#[test] fn scenes_fade_and_save() {
    let mut r = Rig::new(); r.c.run("scene:Night", r.t, &mut r.p);
    r.wait(0.1); assert!(r.p.vol < 0.5 && r.p.vol > 0.2); r.wait(1.0);
    assert!((r.p.vol - 0.2).abs() < 1e-4 && (r.p.bright - 0.25).abs() < 1e-4);
    r.c.save_scene(" Film ", &mut r.p); assert_eq!(r.c.cfg.scenes.last().unwrap().name, "Film");
    r.c.save_scene("Film", &mut r.p); assert_eq!(r.c.cfg.scenes.len(), 3);
}
#[test] fn timer_runs_rings_and_clears() {
    let mut r = Rig::new(); r.slide((0.3, 0.97), (0.5, 0.97));
    let m = (r.c.timer_left(r.t) / 60.0).round(); assert!((8.0..=12.0).contains(&m), "{m}");
    assert_eq!(r.p.status, format!("{m}m"));
    r.t += m * 60.0 - 30.0; r.c.tick(r.t, &mut r.p); assert!(r.p.status.ends_with('s'));
    r.wait(35.0); assert_eq!((r.p.chimes, r.p.status.as_str()), (1, ""));
    r.slide((0.3, 0.97), (0.5, 0.97)); r.slide((0.9, 0.97), (0.2, 0.97)); assert!(r.c.timer_ends.is_none());
}
#[test] fn scroll_glides_after_a_flick_and_a_touch_stops_it() {
    let mut r = Rig::with(|c| c.layers[0].edges[1] = Control::Scroll);
    r.slide((R, 0.2), (R, 0.8)); let s = r.p.scrolled; r.wait(0.2); assert!(r.p.scrolled > s);
    r.touch(&[(0.5, 0.5)]); let s = r.p.scrolled; r.wait(0.5); assert_eq!(r.p.scrolled, s);
}
#[test] fn hud_hides_itself() {
    let mut r = Rig::new(); r.slide((R, 0.3), (R, 0.6)); assert!(r.c.busy()); r.wait(1.5);
    assert_eq!(r.p.hud.last().unwrap()["kind"], "hide"); assert!(!r.c.busy());
}
#[test] fn missing_hardware_says_so() {
    let mut r = Rig::with(|c| c.layers[0].edges[1] = Control::Keylight); r.p.no_keys = true;
    r.slide((R, 0.3), (R, 0.6)); assert_eq!(r.p.hud[0]["text"], "Not available on this Mac");
}
#[test] fn bad_settings_are_repaired() {
    let c: Config = serde_json::from_str(r#"{"speed": 99, "layers": [], "fan": ["x"], "haptics": 9}"#).unwrap();
    let c = c.sane(); assert_eq!((c.speed, c.layers.len(), c.haptics), (4.0, 1, 3)); assert!(c.fan.len() >= 2);
}
#[test] fn first_slide_after_a_settings_change_works() {
    let mut r = Rig::new(); r.c.cancel(r.t, &mut r.p);
    r.slide((R, 0.3), (R, 0.6)); assert!(r.p.vol > 0.7);
}
#[test] fn cancel_mid_slide_waits_for_the_lift() {
    let mut r = Rig::new(); r.drag((R, 0.3), (R, 0.5)); let v = r.p.vol; r.c.cancel(r.t, &mut r.p);
    r.drag((R, 0.5), (R, 0.7)); r.lift(); assert_eq!(r.p.vol, v);
    r.slide((R, 0.3), (R, 0.5)); assert!(r.p.vol > v);
}
#[test] fn lifting_one_of_two_fingers_starts_nothing() {
    let mut r = Rig::new(); r.touch(&[(R, 0.3), (0.5, 0.5)]); r.drag((R, 0.3), (R, 0.6)); r.lift(); assert_eq!(r.p.vol, 0.5);
}
#[test] fn window_walks_the_slots_and_snaps_back() {
    let mut r = Rig::with(|c| c.layers[0].edges[3] = Control::Window);
    r.slide((0.2, 0.03), (0.95, 0.03)); assert_eq!(r.p.slots, [Some(4), Some(5), Some(6)]);
    r.c.run("snapback", r.t, &mut r.p); assert_eq!(r.p.slots.last(), Some(&None));
    r.c.run("snapback", r.t, &mut r.p); assert_eq!(r.p.slots.len(), 4);
}
#[test] fn no_window_says_so() {
    let mut r = Rig::with(|c| c.layers[0].edges[3] = Control::Window); r.p.no_window = true;
    r.slide((0.2, 0.03), (0.9, 0.03)); assert!(r.p.slots.is_empty()); assert_eq!(r.p.hud[0]["text"], "No window to move");
}
#[test] fn slots_are_recognised() {
    assert_eq!((slot_of(0.0, 0.5, 1.0), slot_of(0.5, 0.5, 0.99), slot_of(0.0, 1.0, 1.0), slot_of(0.2, 0.5, 0.6)), (1, 5, FULL, FULL));
}
#[test] fn app_switcher_is_always_let_go() {
    let mut r = Rig::with(|c| c.layers[0].edges[3] = Control::Apps);
    r.slide((0.2, 0.03), (0.6, 0.03)); assert_eq!(r.p.ended, [Control::Apps]);
    r.drag((0.2, 0.03), (0.6, 0.03)); r.touch(&[(0.6, 0.03), (0.5, 0.5)]); assert_eq!(r.p.ended.len(), 2, "a second finger lets go too");
    r.lift(); r.drag((0.2, 0.03), (0.6, 0.03)); r.c.cancel(r.t, &mut r.p); assert_eq!(r.p.ended.len(), 3, "so does a cancel");
}
#[test] fn mouse_sides_work_with_a_hand_resting_on_it() {
    let (mut r, mut s) = (Rig::new(), Sides::new());
    r.c.engine.mouse = true; r.c.engine.aspect = 0.57;
    let rest = Contact { id: 1, x: 0.4, y: 0.7 };
    assert!(s.filter(&[rest]).is_none());
    for i in 0..=40 {
        r.t += 0.01;
        let f = s.filter(&[rest, Contact { id: 2, x: 0.95, y: 0.3 + i as f32 * 0.01 }]).unwrap();
        r.c.frame(&f, r.t, r.m, &mut r.p);
    }
    let f = s.filter(&[rest]).unwrap(); assert!(f.is_empty()); r.c.frame(&f, r.t, r.m, &mut r.p);
    assert!(r.p.vol > 0.75); assert_eq!(r.p.held, [true, false]); assert!(s.filter(&[rest]).is_none());
    // A resting finger that wanders to the side still means nothing.
    assert!(s.filter(&[Contact { id: 1, x: 0.95, y: 0.5 }]).is_none());
}
#[test] fn mouse_has_no_corners_or_ends() {
    let mut r = Rig::new(); r.c.engine.mouse = true; r.c.engine.aspect = 0.57;
    for _ in 0..60 { r.touch(&[(0.05, 0.95)]); } r.lift(); r.slide((0.2, 0.03), (0.9, 0.03));
    assert!(r.p.hud.is_empty() && r.p.steps.is_empty());
}
#[test] fn monitor_messages() {
    use rim_core::ddc;
    assert_eq!(ddc::ask(), [0x82, 0x01, 0x10, 0xfd]);
    assert_eq!(ddc::set(50), [0x84, 0x03, 0x10, 0x00, 0x32, 0x9a]);
    let mut r = [0x6e, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x32, 0];
    r[10] = r[..10].iter().fold(0x50, |a, b| a ^ b);
    assert_eq!(ddc::reply(&r), Some((50, 100)));
    r[9] = 0x33; assert_eq!(ddc::reply(&r), None, "damaged");
    assert_eq!(ddc::reply(&[0; 11]), None, "silence");
}
#[test] fn older_settings_still_load() {
    let mut v = serde_json::to_value(Config::default()).unwrap(); v.as_object_mut().unwrap().remove("mouse");
    assert_eq!(serde_json::from_value::<Config>(v).unwrap(), Config::default());
}
#[test] fn the_ends_stretch_and_let_go_at_once() {
    let mut r = Rig::new();
    r.drag((R, 0.3), (R, 0.95));
    let m = r.p.hud.last().unwrap().clone(); assert_eq!(m["value"], 1.0); assert!(m["push"].as_f64().unwrap() > 0.2, "{m}");
    assert_eq!(r.p.strong, 1, "one firm bump on arrival, none after");
    r.touch(&[(R, 0.93)]); assert!(r.p.vol < 1.0); assert_eq!(r.p.hud.last().unwrap()["push"], 0.0);
    r.drag((R, 0.93), (R, 0.99)); r.lift(); assert_eq!(r.p.hud.last().unwrap()["push"], 0.0, "lifting lets go");
    assert_eq!(r.p.hud.last().unwrap()["icon"], "headphones");
}
#[test] fn outputs_are_named() {
    let mut r = Rig::with(|c| c.layers[0].edges[3] = Control::Output); r.p.outputs = vec!["Speakers", "Headphones", "Desk"];
    r.slide((0.2, 0.03), (0.45, 0.03)); assert_eq!(r.p.hud.last().unwrap()["text"], "Headphones");
    r.p.outputs.clear(); r.slide((0.2, 0.03), (0.45, 0.03)); assert_eq!(r.p.hud.last().unwrap()["text"], "No other output");
}
#[test] fn live_follows_the_finger() {
    let mut r = Rig::new(); assert!(r.c.live().is_none());
    r.drag((R, 0.3), (R, 0.6)); let (c, v) = r.c.live().unwrap(); assert_eq!((c, v), (Control::Volume, r.p.vol));
    r.lift(); assert!(r.c.live().is_none());
}
#[test] fn springs_arrive_and_rest() {
    let mut s = Spring::new(0.0, 26.0, 1.0); s.to = 1.0; let mut top = 0.0f64; let mut n = 0;
    while !s.resting() { s.step(1.0 / 120.0); top = top.max(s.at); n += 1; assert!(n < 120); }
    assert_eq!(s.at, 1.0); assert!(top <= 1.001, "calm springs do not overshoot: {top}");
    let mut b = Spring::new(0.0, 26.0, 0.6); b.to = 1.0; let mut top = 0.0f64; for _ in 0..60 { b.step(1.0 / 60.0); top = top.max(b.at); } assert!((1.02..1.2).contains(&top), "{top}");
    let (mut a, mut c) = (Spring::new(0.0, 20.0, 0.8), Spring::new(0.0, 20.0, 0.8)); a.to = 1.0; c.to = 1.0;
    a.step(0.05); for _ in 0..3 { c.step(0.05 / 3.0); } assert!((a.at - c.at).abs() < 0.01, "a late frame lands in the same place");
}
#[test] fn scenes_from_before_warmth_still_load() {
    let s: Scene = serde_json::from_str(r#"{"name":"Old","volume":0.5,"brightness":null,"keylight":null}"#).unwrap(); assert_eq!(s.warmth, None);
}
#[test] fn bottom_corners_copy_and_paste() {
    let mut r = Rig::new();
    for (x, id) in [(0.03, "copy"), (0.97, "paste")] { r.tap(x, 0.05); r.tap(x, 0.05); assert_eq!(r.p.actions.last().unwrap(), id); r.wait(1.0); }
    r.tap(0.03, 0.05); r.wait(0.05); r.tap(0.97, 0.05); r.wait(1.0); assert_eq!(r.p.actions.len(), 2, "one tap in each is not two in either");
}
#[test] fn palms_and_clicks_are_not_corner_taps() {
    let mut r = Rig::new();
    r.m.typing = true; r.tap(0.97, 0.05); r.tap(0.97, 0.05); assert!(r.p.actions.is_empty(), "typing");
    r.m.typing = false; r.tap(0.97, 0.05); assert!(r.p.actions.is_empty(), "and it does not count towards the next");
    r.wait(1.0); r.m.pressed = true; r.tap(0.97, 0.05); assert!(!r.c.owns_click(r.t), "a real click goes through"); r.tap(0.97, 0.05); assert!(r.p.actions.is_empty(), "clicking");
    r.m.pressed = false; r.wait(1.0); r.tap(0.97, 0.05);
    r.m.pressed = true; r.tap(0.97, 0.05); assert_eq!(r.p.actions, ["paste"], "the click macOS made of the first tap");
}
#[test] fn copy_and_paste_are_offered_once() {
    let load = |s: &str| serde_json::from_str::<Config>(s).unwrap().sane();
    let taps = |c: &Config| [c.corners.join(" "), c.edge_taps.join(" ")];
    assert_eq!(taps(&Config::default().sane()), ["none mute copy paste", "none none none none"]);
    assert_eq!(taps(&load(r#"{"corners":["none","mute","none","none"]}"#)), ["none mute copy paste", "none none none none"]);
    // Corners in use are left alone, and the edge on that side takes it.
    let c = load(r#"{"corners":["none","mute","lock","app:Mail"]}"#);
    assert_eq!(taps(&c), ["none mute lock app:Mail", "copy paste none none"]);
    assert_eq!(taps(&load(r#"{"corners":["none","mute","lock","none"]}"#)), ["none mute lock paste", "copy none none none"]);
    // The version before offered only the corners, so someone with both in use got neither.
    assert_eq!(taps(&load(r#"{"offered":1,"corners":["none","mute","lock","dark"]}"#)), ["none mute lock dark", "copy paste none none"]);
    assert_eq!(taps(&load(r#"{"offered":1,"corners":["copy","mute","lock","dark"]}"#)), ["copy mute lock dark", "none paste none none"]);
    let mut c = c; c.edge_taps = ["none"; 4].map(String::from);
    assert_eq!(load(&serde_json::to_string(&c).unwrap()).edge_taps[0], "none", "and no means no");
}
#[test] fn edges_can_be_double_tapped() {
    let mut r = Rig::with(|c| c.edge_taps = ["copy", "paste", "lock", "dark"].map(String::from));
    for (x, y, id) in [(0.02, 0.5, "copy"), (0.98, 0.5, "paste"), (0.5, 0.97, "lock"), (0.5, 0.03, "dark")] {
        r.tap(x, y); assert!(r.c.owns_click(r.t)); r.tap(x, y); assert_eq!(r.p.actions.last().unwrap(), id); r.wait(1.0);
    }
    r.tap(0.02, 0.3); r.tap(0.02, 0.7); r.wait(1.0); r.tap(0.02, 0.5); r.tap(0.98, 0.5); r.wait(1.0); assert_eq!(r.p.actions.len(), 4, "two places are not a double tap");
    let v = r.p.vol; r.slide((R, 0.3), (R, 0.6)); assert!(r.p.vol > v); assert_eq!(r.p.actions.len(), 4, "a slide is still a slide");
    let mut r = Rig::new(); r.tap(0.02, 0.5); assert!(!r.c.owns_click(r.t), "without a job, the click goes through"); r.tap(0.02, 0.5); assert!(r.p.actions.is_empty());
    let mut r = Rig::with(|c| c.edge_taps[1] = "paste".into()); r.tap(0.5, 0.5); r.tap(0.5, 0.5); assert!(r.p.actions.is_empty(), "nor in the middle");
}
/// Taps the way fingers make them: not at the very rim, and rolling a little.
fn edges() -> Rig { Rig::with(|c| c.edge_taps = ["copy", "paste", "none", "none"].map(String::from)) }
#[test] fn edge_taps_land_a_centimetre_in() {
    for x in [0.01, 0.04, 0.06, 0.075] {
        let mut r = edges(); r.tap(x, 0.5); r.tap(x, 0.5); r.tap(1.0 - x, 0.4); r.tap(1.0 - x, 0.4); assert_eq!(r.p.actions, ["copy", "paste"], "{x}");
    }
    let mut r = edges(); r.tap(0.12, 0.5); r.tap(0.12, 0.5); assert!(r.p.actions.is_empty(), "but not further");
    let mut r = edges(); r.slide((0.93, 0.3), (0.93, 0.7)); assert_eq!(r.p.vol, 0.5, "and slides start where they did");
}
#[test] fn a_rolling_finger_still_taps() {
    for (dx, dy) in [(0.02, 0.0), (0.0, 0.035), (0.014, 0.025), (0.0, -0.03)] {
        let mut r = edges();
        for _ in 0..2 { for f in 0..8 { let k = f as f32 / 7.0; r.touch(&[(0.98 - dx * k, 0.5 + dy * k)]); } r.lift(); }
        assert_eq!(r.p.actions, ["paste"], "{dx} {dy}"); assert!((r.p.vol - 0.5).abs() < 1e-4, "the level is put back: {}", r.p.vol); assert_eq!(r.p.held.iter().filter(|h| **h).count(), r.p.held.iter().filter(|h| !**h).count());
    }
    let mut r = edges(); r.slide((R, 0.5), (R, 0.53)); assert!(r.p.vol > 0.5, "a slow small slide is still a slide");
    let mut r = Rig::new(); for f in 0..8 { r.touch(&[(R, 0.5 + 0.005 * f as f32)]); } r.lift(); assert!(r.p.vol > 0.5, "and a quick one, where taps have no job");
}
#[test] fn the_log_says_why() {
    let mut r = edges(); r.tap(0.12, 0.5); r.tap(0.02, 0.5); r.tap(0.02, 0.5); r.wait(1.0); r.m.typing = true; r.tap(0.02, 0.5); r.m.typing = false; r.m.pressed = true; r.tap(0.02, 0.5); r.m.pressed = false;
    for _ in 0..30 { r.touch(&[(0.02, 0.5)]); } r.lift(); r.touch(&[(0.02, 0.5), (0.4, 0.5)]); r.lift(); r.tap(0.5, 0.5);
    let said: Vec<_> = r.c.engine.log.iter().map(|l| l.split(": ").last().unwrap()).collect();
    assert_eq!(said, ["not on a spot", "first tap", "double tap", "right after a key", "pressed down", "held too long", "more than one finger"]);
}
#[test] fn a_click_elsewhere_after_an_edge_tap_is_yours() {
    let mut r = edges(); r.tap(0.02, 0.5); assert!(r.c.owns_click(r.t));
    r.touch(&[(0.02, 0.5)]); assert!(r.c.owns_click(r.t), "the second tap"); r.lift();
    for at in [vec![(0.5, 0.5)], vec![(0.98, 0.5)], vec![(0.02, 0.5), (0.5, 0.5)]] {
        r.wait(1.0); r.tap(0.02, 0.5); r.touch(&at); assert!(!r.c.owns_click(r.t), "{at:?}"); r.lift();
    }
}
