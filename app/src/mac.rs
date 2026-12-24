//! The Mac app: menu bar item, glass panel, HUD, and the glue between them and the controller.
use crate::sys;
use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{class, define_class, msg_send, sel, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_web_kit::*;
use rim_core::config::{slot_of, SLOTS};
use rim_core::{Config, Control, Controller, Platform};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::NonNull;

const PANEL_W: f64 = 320.0;
const RADIUS: f64 = 28.0;
const FAN: f64 = 300.0;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static KEYS: RefCell<Option<Option<(Retained<AnyObject>, u64)>>> = const { RefCell::new(None) };
    static FAST: Cell<bool> = const { Cell::new(false) };
}

fn mtm() -> MainThreadMarker { MainThreadMarker::new().expect("main thread") }
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "RimPanel"]
    struct Glass;
    impl Glass {
        // Borderless windows refuse the keyboard by default; the panel has text fields.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { !self.ignoresMouseEvents() }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RimHub"]
    struct Hub;
    unsafe impl NSObjectProtocol for Hub {}
    unsafe impl WKScriptMessageHandler for Hub {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        unsafe fn message(&self, _c: &WKUserContentController, m: &WKScriptMessage) {
            let body = unsafe { m.body() };
            if let Ok(s) = body.downcast::<NSString>() {
                if let Ok(v) = serde_json::from_str::<Value>(&s.to_string()) { with(|a| a.message(v)); }
            }
        }
    }
    impl Hub {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _s: Option<&AnyObject>) { with(|a| a.toggle_panel()); }
        #[unsafe(method(slow:))]
        fn slow(&self, _t: Option<&AnyObject>) { with(|a| a.slow()); }
        #[unsafe(method(fast:))]
        fn fast(&self, t: &NSTimer) {
            if !with(|a| a.fast()).unwrap_or(false) { t.invalidate(); FAST.set(false); }
        }
        #[unsafe(method(woke:))]
        fn woke(&self, _n: Option<&AnyObject>) { with(|a| a.restart_trackpads()); }
        #[unsafe(method(quitting:))]
        fn quitting(&self, _n: Option<&AnyObject>) { with(|a| a.shutdown()); }
    }
);

/// A borderless window with system glass behind a transparent web view.
struct Surface { win: Retained<Glass>, glass: Retained<NSView>, web: Retained<WKWebView> }

impl Surface {
    fn new(hub: &Hub, html: &str, size: NSSize, level: isize) -> Self {
        let m = mtm();
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), size);
        let win: Allocated<Glass> = Glass::alloc(m);
        let win: Retained<Glass> = unsafe {
            msg_send![win, initWithContentRect: rect, styleMask: NSWindowStyleMask::NonactivatingPanel, backing: NSBackingStoreType::Buffered, defer: false]
        };
        win.setOpaque(false);
        win.setBackgroundColor(Some(&NSColor::clearColor()));
        win.setLevel(level);
        win.setHidesOnDeactivate(false);
        unsafe { win.setReleasedWhenClosed(false) };
        win.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle);

        let glass = glass_view(m, rect);
        let cfg = unsafe { WKWebViewConfiguration::new(m) };
        unsafe { cfg.userContentController().addScriptMessageHandler_name(ProtocolObject::from_ref(hub), ns_string!("rim")) };
        let web = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(m), rect, &cfg) };
        let fill = NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
        web.setAutoresizingMask(fill);
        unsafe {
            let _: () = msg_send![&*web, setValue: &*NSNumber::new_bool(false), forKey: ns_string!("drawsBackground")];
            web.loadHTMLString_baseURL(&NSString::from_str(&page(html)), None);
        }
        let root = NSView::initWithFrame(NSView::alloc(m), rect);
        root.setWantsLayer(true);
        root.addSubview(&glass);
        root.addSubview(&web);
        win.setContentView(Some(&root));
        Surface { win, glass, web }
    }

    fn js(&self, name: &str, arg: &Value) {
        // JSON is valid JavaScript, and nothing here comes from outside the app.
        let s = NSString::from_str(&format!("window.rim&&rim.{name}({arg})"));
        unsafe { self.web.evaluateJavaScript_completionHandler(&s, None) };
    }

    fn shape(&self, frame: NSRect, glass: NSRect, radius: f64) {
        self.win.setFrame_display(frame, true);
        self.glass.setFrame(glass);
        if glass_class().is_some() { unsafe { let _: () = msg_send![&*self.glass, setCornerRadius: radius]; } }
        else if let Some(l) = self.glass.layer() { unsafe { let _: () = msg_send![&*l, setCornerRadius: radius]; } }
        // Liquid Glass draws a shadow of its own, which the window would cut off square at the corners.
        if let Some(l) = self.win.contentView().and_then(|v| v.layer()) {
            let whole = glass.size.width == frame.size.width && glass.size.height == frame.size.height;
            unsafe { let _: () = msg_send![&*l, setCornerRadius: if whole { radius } else { 0.0 }]; let _: () = msg_send![&*l, setMasksToBounds: whole]; }
        }
        self.win.invalidateShadow();
    }
}

fn page(html: &str) -> String {
    let html = html.replace("/*SHARED*/", include_str!("../../ui/shared.js"));
    if glass_class().is_some() { html.replacen("<html", "<html data-liquid", 1) } else { html }
}

/// Liquid Glass arrived in macOS 26. Before that, the system blur is the closest thing.
fn glass_class() -> Option<&'static AnyClass> { AnyClass::get(c"NSGlassEffectView") }

fn glass_view(m: MainThreadMarker, rect: NSRect) -> Retained<NSView> {
    if let Some(c) = glass_class() {
        unsafe {
            let v: Allocated<NSView> = msg_send![c, alloc];
            return msg_send![v, initWithFrame: rect];
        }
    }
    let v = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(m), rect);
    v.setMaterial(NSVisualEffectMaterial::HUDWindow);
    v.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    v.setState(NSVisualEffectState::Active);
    v.setWantsLayer(true);
    if let Some(l) = v.layer() { unsafe { let _: () = msg_send![&*l, setMasksToBounds: true]; } }
    v.into_super()
}

/// Everything the controller asks of the Mac.
struct Mac { hud: Surface, item: Retained<NSStatusItem>, awake: Option<Child>, scroll_rest: f32, hud_kind: String, moving: Option<(sys::Window, sys::Rect, sys::Rect)> }

impl Platform for Mac {
    fn get(&mut self, c: Control) -> Option<f32> { sys::get_level(c) }
    fn set(&mut self, c: Control, v: f32) { sys::set_level(c, v) }
    fn step(&mut self, c: Control, dir: i32) {
        if c == Control::Track { media(if dir > 0 { 17 } else { 18 }) } else { sys::step(c, dir) }
    }
    fn end(&mut self, _c: Control) { sys::release_keys() }
    fn window_slot(&mut self) -> Option<usize> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let w = sys::Window::front(app.processIdentifier())?;
        let f = w.frame()?;
        let s = screen_of(f)?;
        self.moving = Some((w, f, s));
        Some(slot_of((f.x - s.x) / s.w, f.w / s.w, f.h / s.h))
    }
    fn window(&mut self, slot: Option<usize>) -> bool {
        let Some((w, was, s)) = &self.moving else { return false };
        w.set_frame(match slot {
            Some(i) => { let (x, share) = SLOTS[i]; sys::Rect { x: s.x + s.w * x, y: s.y, w: s.w * share, h: s.h } }
            None => *was,
        })
    }
    fn scroll(&mut self, amount: f32) {
        self.scroll_rest += amount * 5000.0;
        let px = self.scroll_rest.trunc();
        self.scroll_rest -= px;
        if px != 0.0 { sys::scroll(px as i32); }
    }
    fn action(&mut self, id: &str) -> Option<String> {
        let on = |b: bool, y: &str, n: &str| Some(if b { y } else { n }.to_string());
        match id {
            "mute" => on(sys::toggle_mute(false)?, "Muted", "Sound on"),
            "mic" => on(sys::toggle_mute(true)?, "Mic off", "Mic on"),
            "play" => { media(16); Some("Play or pause".into()) }
            "next" => { media(17); Some("Next".into()) }
            "previous" => { media(18); Some("Previous".into()) }
            "dark" => on(sys::toggle_dark()?, "Dark", "Light"),
            "lock" => sys::lock_screen().then(|| "Locked".into()),
            "awake" => {
                if let Some(mut c) = self.awake.take() { let _ = c.kill(); let _ = c.wait(); return Some("Can sleep again".into()); }
                // -w ties it to Rim, so a crash can never leave the Mac awake.
                self.awake = Command::new("/usr/bin/caffeinate").args(["-di", "-w", &std::process::id().to_string()]).spawn().ok();
                self.awake.is_some().then(|| "Staying awake".into())
            }
            "screenshot" => open(&["-a", "Screenshot"], "Screenshot"),
            "mission" => open(&["-a", "Mission Control"], "Mission Control"),
            "desktop" => spawn("/System/Applications/Mission Control.app/Contents/MacOS/Mission Control", &["1"], "Desktop"),
            _ => match id.split_once(':') {
                Some(("app", name)) => open(&["-a", name], name),
                Some(("shortcut", name)) => spawn("/usr/bin/shortcuts", &["run", name], name),
                _ => None,
            },
        }
    }
    fn haptic(&mut self, strength: u8) {
        if !sys::haptic(strength) {
            let p = NSHapticFeedbackManager::defaultPerformer();
            p.performFeedbackPattern_performanceTime(NSHapticFeedbackPattern::LevelChange, NSHapticFeedbackPerformanceTime::Now);
        }
    }
    fn hud(&mut self, msg: Value) {
        let kind = msg["kind"].as_str().unwrap_or("hide").to_string();
        self.hud.js("hud", &msg);
        if kind == "hide" { fade(&self.hud.win, 0.0, 0.25); self.hud_kind = kind; return; }
        let place = format!("{kind}{}{}", msg["edge"].as_str().unwrap_or(""), msg["corner"].as_str().unwrap_or(""));
        if place != self.hud_kind {
            if let Some(s) = screen() { place_hud(&self.hud, &kind, &msg, s); }
            self.hud_kind = place;
            fade(&self.hud.win, 1.0, 0.12);
        }
    }
    fn pointer(&mut self, held: bool) { sys::hold_pointer(held) }
    fn status(&mut self, text: &str) {
        if let Some(b) = self.item.button(mtm()) {
            b.setTitle(&NSString::from_str(text));
            b.setImagePosition(if text.is_empty() { NSCellImagePosition::ImageOnly } else { NSCellImagePosition::ImageLeft });
        }
    }
    fn chime(&mut self) { if let Some(s) = NSSound::soundNamed(ns_string!("Glass")) { s.play(); } }
}

fn spawn(cmd: &str, args: &[&str], text: &str) -> Option<String> {
    let mut c = Command::new(cmd).args(args).spawn().ok()?;
    std::thread::spawn(move || { let _ = c.wait(); });
    Some(text.into())
}
fn open(args: &[&str], text: &str) -> Option<String> { spawn("/usr/bin/open", args, text) }

fn media(key: isize) {
    for down in [true, false] {
        let state = if down { 0xa } else { 0xb };
        let e = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined, NSPoint::new(0.0, 0.0), NSEventModifierFlags(state << 8), 0.0, 0, None, 8, (key << 16) | ((state as isize) << 8), -1,
        );
        if let Some(c) = e.and_then(|e| e.CGEvent()) { sys::post(&*c as *const _ as sys::Ref); }
    }
}

/// Read the keyboard light, or set it. None if this Mac has none.
pub fn keylight(set: Option<f32>) -> Option<f32> {
    KEYS.with_borrow_mut(|k| {
        let found = k.get_or_insert_with(|| {
            sys::load("/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness");
            let c = AnyClass::get(c"KeyboardBrightnessClient")?;
            unsafe {
                let client: Option<Retained<AnyObject>> = msg_send![c, new];
                let client = client?;
                for s in [sel!(brightnessForKeyboard:), sel!(setBrightness:forKeyboard:)] {
                    if !responds(&client, s) { return None; }
                }
                let mut id = 1u64;
                if responds(&client, sel!(copyKeyboardBacklightIDs)) {
                    let ids: Option<Retained<NSArray<NSNumber>>> = msg_send![&*client, copyKeyboardBacklightIDs];
                    id = ids?.firstObject()?.unsignedLongLongValue();
                }
                Some((client, id))
            }
        });
        let (client, id) = found.as_ref()?;
        unsafe {
            match set {
                Some(v) => { let _: bool = msg_send![&**client, setBrightness: v, forKeyboard: *id]; Some(v) }
                None => Some(msg_send![&**client, brightnessForKeyboard: *id]),
            }
        }
    })
}
fn responds(o: &AnyObject, s: Sel) -> bool { unsafe { msg_send![o, respondsToSelector: s] } }

/// The screen with the pointer on it.
fn screen() -> Option<NSRect> {
    let p = NSEvent::mouseLocation();
    let all = NSScreen::screens(mtm());
    let hit = all.iter().find(|s| { let f = s.frame(); p.x >= f.origin.x && p.x < f.origin.x + f.size.width && p.y >= f.origin.y && p.y <= f.origin.y + f.size.height });
    hit.or_else(|| NSScreen::mainScreen(mtm())).map(|s| s.visibleFrame())
}

/// The usable part of the screen a window is mostly on, measured down from the main screen's top left.
fn screen_of(f: sys::Rect) -> Option<sys::Rect> {
    let all = NSScreen::screens(mtm());
    let top = all.firstObject()?.frame().size.height;
    let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
    let flip = |r: NSRect| sys::Rect { x: r.origin.x, y: top - r.origin.y - r.size.height, w: r.size.width, h: r.size.height };
    let hit = all.iter().find(|s| { let r = flip(s.frame()); cx >= r.x && cx < r.x + r.w && cy >= r.y && cy < r.y + r.h });
    hit.or_else(|| all.firstObject()).map(|s| flip(s.visibleFrame()))
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect { NSRect::new(NSPoint::new(x, y), NSSize::new(w, h)) }

fn place_hud(hud: &Surface, kind: &str, msg: &Value, s: NSRect) {
    let (x, y, w, h) = (s.origin.x, s.origin.y, s.size.width, s.size.height);
    let gap = 14.0;
    if kind == "fan" {
        let c = msg["corner"].as_str().unwrap_or("tl");
        let (right, top) = (c.ends_with('r'), c.starts_with('t'));
        // A full disc centred on the screen's corner; the window clips it to a quarter.
        let win = rect(if right { x + w - FAN } else { x }, if top { y + h - FAN } else { y }, FAN, FAN);
        let glass = rect(if right { 0.0 } else { -FAN }, if top { 0.0 } else { -FAN }, FAN * 2.0, FAN * 2.0);
        return hud.shape(win, glass, FAN);
    }
    let edge = if kind == "level" { msg["edge"].as_str().unwrap_or("") } else { "" };
    let (ww, hh) = match edge { "left" | "right" => (56.0, 232.0), "top" | "bottom" => (300.0, 56.0), _ => (240.0, 56.0) };
    let (cx, cy) = (x + (w - ww) / 2.0, y + (h - hh) / 2.0);
    let r = match edge {
        "left" => rect(x + gap, cy, ww, hh),
        "right" => rect(x + w - ww - gap, cy, ww, hh),
        "bottom" => rect(cx, y + gap, ww, hh),
        _ => rect(cx, y + h - hh - gap, ww, hh),
    };
    hud.shape(r, rect(0.0, 0.0, ww, hh), 28.0);
}

fn fade(win: &Glass, to: f64, over: f64) {
    unsafe {
        let c = class!(NSAnimationContext);
        let _: () = msg_send![c, beginGrouping];
        let ctx: Retained<AnyObject> = msg_send![c, currentContext];
        let _: () = msg_send![&*ctx, setDuration: over];
        let a: Retained<AnyObject> = msg_send![win, animator];
        let _: () = msg_send![&*a, setAlphaValue: to];
        let _: () = msg_send![c, endGrouping];
    }
}

struct App {
    c: Controller,
    mac: Mac,
    panel: Surface,
    hub: Retained<Hub>,
    open: bool,
    closed_at: f64,
    dirty: bool,
    devices: usize,
    displays: u32,
    pages: [bool; 2],
    last_touch: f64,
    beat: u32,
    welcome: bool,
    last_sent: f64,
    front: (String, String),
    _monitor: Option<Retained<AnyObject>>,
}

fn config_path() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/Rim/config.json")
}
fn load_config() -> Config {
    let Ok(s) = std::fs::read_to_string(config_path()) else { return Config::default() };
    serde_json::from_str(&s).unwrap_or_else(|_| {
        // Keep the file we could not read: someone may have edited it by hand.
        let _ = std::fs::rename(config_path(), config_path().with_extension("broken.json"));
        Config::default()
    })
}

fn front_app() -> (String, String) {
    let Some(a) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return Default::default() };
    (a.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(), a.localizedName().map(|s| s.to_string()).unwrap_or_default())
}

fn login_service() -> Option<Retained<AnyObject>> {
    sys::load("/System/Library/Frameworks/ServiceManagement.framework/ServiceManagement");
    unsafe { msg_send![AnyClass::get(c"SMAppService")?, mainAppService] }
}

impl App {
    fn on_frame(&mut self, f: sys::Frame) {
        if self.open && !f.mouse && (f.time - self.last_sent > 0.03 || f.contacts.is_empty()) {
            self.last_sent = f.time;
            let pts: Vec<[f32; 2]> = f.contacts.iter().map(|c| [c.x, c.y]).collect();
            self.panel.js("touch", &json!(pts));
        }
        let first = f.time - self.last_touch > 0.3;
        self.last_touch = f.time;
        if first {
            self.front = front_app();
            self.c.set_app(&self.front.0);
            sys::filter(true);
        }
        if !self.c.sliding() { self.c.engine.aspect = f.aspect; self.c.engine.mouse = f.mouse; }
        self.c.frame(&f.contacts, f.time, sys::mods(), &mut self.mac);
        if f.contacts.is_empty() && self.c.owns_click(f.time) { sys::drop_clicks_until(f.time + 0.3); }
        if !f.contacts.is_empty() { sys::drop_clicks_until(0.0); }
        if self.open && self.c.sliding() { self.send_levels(); }
        self.speed_up();
    }

    fn speed_up(&mut self) {
        if self.c.busy() && !FAST.get() {
            FAST.set(true);
            timer(&self.hub, 1.0 / 60.0, sel!(fast:));
        }
    }

    fn fast(&mut self) -> bool { self.c.tick(sys::now(), &mut self.mac); self.c.busy() }

    fn slow(&mut self) {
        let t = sys::now();
        self.c.tick(t, &mut self.mac);
        // Fingers gone without a goodbye, such as a trackpad losing power mid-slide.
        if sys::pointer_held() && t - self.last_touch > 2.0 { self.c.cancel(t, &mut self.mac); sys::hold_pointer(false); }
        if t - self.last_touch > 1.0 { sys::filter(false); }
        if sys::trusted() { sys::install_filter(); }
        self.beat = self.beat.wrapping_add(1);
        if self.beat % 4 == 0 && sys::trackpad_count() != self.devices { self.restart_trackpads(); }
        let n = sys::display_count();
        if n != self.displays { self.displays = n; sys::look_for_monitor(); }
        // A menu bar app is easy to miss, so the first launch opens the panel by itself.
        if std::mem::take(&mut self.welcome) { self.toggle_panel(); }
        if self.dirty { self.save(); }
        if self.open { self.send_state(); }
        self.speed_up();
    }

    fn restart_trackpads(&mut self) {
        self.displays = 0; // waking can bring a different monitor back
        self.c.cancel(sys::now(), &mut self.mac);
        sys::hold_pointer(false);
        self.devices = sys::start_trackpads(|f| { with(|a| a.on_frame(f)); });
    }

    fn save(&mut self) {
        let p = config_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let tmp = p.with_extension("tmp");
        let ok = serde_json::to_string_pretty(&self.c.cfg).is_ok_and(|s| std::fs::write(&tmp, s).is_ok() && std::fs::rename(&tmp, &p).is_ok());
        if ok { self.dirty = false; }
    }

    fn shutdown(&mut self) {
        sys::hold_pointer(false);
        sys::release_keys();
        if self.dirty { self.save(); }
        if let Some(mut c) = self.mac.awake.take() { let _ = c.kill(); }
    }

    fn check(&mut self) -> String {
        let mut lines = vec![format!("Rim {}", env!("CARGO_PKG_VERSION"))];
        lines.extend(health(self.devices));
        lines.push(format!("{} Panel and HUD pages", if self.pages == [true; 2] { "ok  " } else { "FAIL" }));
        if let Some(c) = last_crash() { lines.push(format!("Last crash:\n{c}")); }
        lines.join("\n")
    }

    fn levels(&mut self) -> Value {
        let l = |c| sys::get_level(c);
        json!({"volume": l(Control::Volume), "brightness": l(Control::Brightness), "keylight": l(Control::Keylight), "mic": l(Control::Mic)})
    }
    fn send_levels(&mut self) { let l = self.levels(); self.panel.js("levels", &l); }
    fn send_state(&mut self) {
        let login: Option<isize> = login_service().map(|s| unsafe { msg_send![&*s, status] });
        let v = json!({
            "config": self.c.cfg, "levels": self.levels(), "layer": self.c.layer(), "timer": self.c.timer_left(sys::now()),
            "awake": self.mac.awake.is_some(), "trusted": sys::trusted(), "login": login == Some(1),
            "app": {"bundle": self.front.0, "name": self.front.1}, "trackpad": sys::has_trackpad(), "build": env!("CARGO_PKG_VERSION"),
        });
        self.panel.js("state", &v);
    }

    fn message(&mut self, m: Value) {
        let t = sys::now();
        let text = |k: &str| m[k].as_str().unwrap_or("").to_string();
        match m["op"].as_str().unwrap_or("") {
            "ready" => self.pages[(m["from"] == "hud") as usize] = true,
            "config" => {
                let Ok(cfg) = serde_json::from_value::<Config>(m["config"].clone()) else { return };
                self.c.cancel(t, &mut self.mac);
                self.c.cfg = cfg.sane();
                sys::MOUSE.store(self.c.cfg.mouse, std::sync::atomic::Ordering::Relaxed);
                self.dirty = true;
                return; // the panel already shows what it sent
            }
            "run" => { self.c.run(&text("id"), t, &mut self.mac); self.speed_up(); }
            "scene" => { self.c.save_scene(&text("name"), &mut self.mac); self.dirty = true; }
            "size" => { self.size_panel(m["h"].as_f64().unwrap_or(400.0)); return; }
            "login" => if let Some(s) = login_service() {
                let none: *mut *mut AnyObject = std::ptr::null_mut();
                let _: bool = unsafe { if m["on"] == true { msg_send![&*s, registerAndReturnError: none] } else { msg_send![&*s, unregisterAndReturnError: none] } };
            },
            "trust" => {
                self.close_panel();
                let yes = NSNumber::new_bool(true);
                let d = NSDictionary::from_slices(&[ns_string!("AXTrustedCheckOptionPrompt")], &[&*yes]);
                sys::ask_trust(Retained::as_ptr(&d) as sys::Ref);
                return;
            }
            "check" => {
                let text = self.check();
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                let ok = board.setString_forType(&NSString::from_str(&text), unsafe { NSPasteboardTypeString });
                self.panel.js("copied", &json!(ok));
                return;
            }
            "close" => { self.close_panel(); return; }
            "quit" => { self.shutdown(); NSApplication::sharedApplication(mtm()).terminate(None); return; }
            _ => return,
        }
        self.send_state();
    }

    /// Grow downward from the menu bar.
    fn size_panel(&mut self, h: f64) {
        let h = h.clamp(120.0, 900.0);
        let f = self.panel.win.frame();
        let top = f.origin.y + f.size.height;
        self.panel.shape(rect(f.origin.x, top - h, PANEL_W, h), rect(0.0, 0.0, PANEL_W, h), RADIUS);
    }

    fn toggle_panel(&mut self) {
        if self.open { return self.close_panel(); }
        // The click that closed it, through the outside-click monitor, is also a click on the icon.
        if sys::now() - self.closed_at < 0.2 { return; }
        let Some(b) = self.mac.item.button(mtm()) else { return };
        let Some(w) = b.window() else { return };
        let at = w.frame();
        let h = self.panel.win.frame().size.height;
        let mut x = at.origin.x + at.size.width / 2.0 - PANEL_W / 2.0;
        if let Some(s) = w.screen() { let v = s.visibleFrame(); x = x.clamp(v.origin.x + 8.0, (v.origin.x + v.size.width - PANEL_W - 8.0).max(v.origin.x + 8.0)); }
        self.panel.shape(rect(x, at.origin.y - h - 6.0, PANEL_W, h), rect(0.0, 0.0, PANEL_W, h), RADIUS);
        self.front = front_app();
        self.c.set_app(&self.front.0);
        self.open = true;
        sys::WATCH.store(true, std::sync::atomic::Ordering::Relaxed);
        self.send_state();
        self.panel.js("opened", &json!(self.c.layer()));
        self.panel.win.makeKeyAndOrderFront(None);
    }

    fn close_panel(&mut self) {
        if !self.open { return; }
        self.open = false;
        self.closed_at = sys::now();
        sys::WATCH.store(false, std::sync::atomic::Ordering::Relaxed);
        self.panel.win.orderOut(None);
        if self.dirty { self.save(); }
    }
}

/// What works on this Mac and what does not. Reads levels and writes the same ones back; changes nothing.
fn health(devices: usize) -> Vec<String> {
    let mut out = vec![];
    let mut say = |name: &str, ok: bool, more: String| out.push(format!("{} {name}{}{more}", if ok { "ok  " } else { "FAIL" }, if more.is_empty() { "" } else { ": " }));
    let model = Command::new("/usr/sbin/sysctl").args(["-n", "hw.model"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    say("Mac", true, format!("{model}, {}, {}", std::env::consts::ARCH, NSProcessInfo::processInfo().operatingSystemVersionString()));
    say("Touch devices", sys::has_trackpad(), format!("{devices} listed, {:?}", sys::describe_pads()));
    say("Touch frames", sys::FRAMES.load(std::sync::atomic::Ordering::Relaxed) > 0, format!("{} since launch", sys::FRAMES.load(std::sync::atomic::Ordering::Relaxed)));
    say("Haptic tick", sys::haptic(2), String::new());
    for (name, c) in [("Volume", Control::Volume), ("Mic level", Control::Mic), ("Brightness", Control::Brightness), ("Key light", Control::Keylight)] {
        match sys::get_level(c) {
            // Muted reads as zero. Writing that back would lose the level underneath.
            Some(v) if v == 0.0 => say(name, true, "zero or muted, left alone".into()),
            Some(v) => { sys::set_level(c, v); let back = sys::get_level(c).unwrap_or(-1.0); say(name, (back - v).abs() < 0.02, format!("{v:.3}, {back:.3} after writing it back")); }
            None => say(name, false, "not found".into()),
        }
    }
    say("Other monitor", true, match sys::monitor_brightness() { Some(v) => format!("answers, {v:.2}"), None => "none that answers".into() });
    let solid = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency();
    say("Glass", true, format!("{}{}", if glass_class().is_some() { "Liquid Glass" } else { "system blur" }, if solid { ", but Reduce transparency is on in System Settings, so it looks solid" } else { "" }));
    say("Accessibility", sys::trusted(), String::new());
    say("Pointer filter", sys::filter_ready(), String::new());
    let keys: Vec<_> = "z=-[]".chars().map(|c| (c, sys::key_for(c))).collect();
    say("Keyboard layout", keys[0].1.is_some(), format!("{keys:?}"));
    let win = NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|a| sys::Window::front(a.processIdentifier())).and_then(|w| w.frame());
    say("Front window", win.is_some() || sys::trusted(), win.map(|f| format!("{:.0}×{:.0}", f.w, f.h)).unwrap_or("none open".into()));
    say("Dark mode", sys::has("dark"), String::new());
    say("Lock", sys::has("lock"), String::new());
    say("Login item", login_service().is_some(), String::new());
    out
}

fn log_path() -> PathBuf { PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Logs/Rim.log") }

/// Keep the reason for a crash where the health check can find it.
fn keep_crashes() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) { let _ = writeln!(f, "{} {p}", env!("CARGO_PKG_VERSION")); }
        usual(p);
    }));
}
fn last_crash() -> Option<String> {
    let s = std::fs::read_to_string(log_path()).ok()?;
    let lines: Vec<&str> = s.lines().collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(4)..].join("\n"))
}

/// `Rim --check`: the health check without the app, for when the app will not open.
pub fn check_only() {
    let _app = NSApplication::sharedApplication(mtm());
    if sys::trusted() { sys::install_filter(); }
    let n = sys::start_trackpads(|_| {});
    sys::look_for_monitor();
    println!("Rest a finger on the trackpad for two seconds.");
    std::thread::sleep(std::time::Duration::from_secs(2));
    println!("Rim {}\n{}", env!("CARGO_PKG_VERSION"), health(n).join("\n"));
    if let Some(c) = last_crash() { println!("Last crash:\n{c}"); }
}

fn timer(hub: &Hub, every: f64, s: Sel) {
    unsafe {
        let t = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(every, hub, s, None, true);
        t.setTolerance(every * 0.1);
        NSRunLoop::mainRunLoop().addTimer_forMode(&t, NSRunLoopCommonModes);
    }
}

/// `play` runs the made-up gestures in play.rs, with their own settings, and never touches the saved ones.
pub fn run(play: bool) {
    let m = mtm();
    let app = NSApplication::sharedApplication(m);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    sys::now();
    keep_crashes();

    let hub: Retained<Hub> = unsafe { msg_send![Hub::alloc(m), init] };
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0);
    if let Some(b) = item.button(m) {
        let img = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(include_bytes!("../assets/menu.png")));
        if let Some(img) = img {
            img.setSize(NSSize::new(18.0, 18.0));
            img.setTemplate(true);
            b.setImage(Some(&img));
        }
        unsafe { b.setTarget(Some(&hub)); b.setAction(Some(sel!(clicked:))); }
    }

    let hud = Surface::new(&hub, include_str!("../../ui/hud.html"), NSSize::new(240.0, 56.0), 25);
    hud.win.setIgnoresMouseEvents(true);
    hud.win.setAlphaValue(0.0);
    hud.win.orderFrontRegardless();
    let panel = Surface::new(&hub, include_str!("../../ui/panel.html"), NSSize::new(PANEL_W, 420.0), 25);
    panel.win.setHasShadow(true);

    // A click anywhere else closes the panel.
    let outside = RcBlock::new(|_: NonNull<NSEvent>| { with(|a| a.close_panel()); });
    let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown, &outside);

    let first = !play && !config_path().exists();
    let c = Controller::new(if play { crate::play::config() } else { load_config() });
    sys::MOUSE.store(c.cfg.mouse, std::sync::atomic::Ordering::Relaxed);
    let mac = Mac { hud, item, awake: None, scroll_rest: 0.0, hud_kind: "hide".into(), moving: None };
    let mut a = App { c, mac, panel, hub: hub.clone(), open: false, closed_at: -1.0, dirty: first, devices: 0, displays: 0, pages: [false; 2], last_touch: 0.0, beat: 0, welcome: first || play, last_sent: 0.0, front: Default::default(), _monitor: monitor };
    a.devices = sys::start_trackpads(|f| { with(|a| a.on_frame(f)); });
    APP.set(Some(a));

    unsafe {
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(&hub, sel!(woke:), Some(NSWorkspaceDidWakeNotification), None);
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&hub, sel!(quitting:), Some(NSApplicationWillTerminateNotification), None);
    }
    timer(&hub, 1.0, sel!(slow:));
    if play { std::thread::spawn(crate::play::go); }
    app.run();
}
