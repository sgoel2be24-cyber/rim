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
use rim_core::{Config, Control, Controller, Platform, Spring};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::NonNull;
use std::sync::Arc;

const PANEL_W: f64 = 320.0;
const RADIUS: f64 = 28.0;
const FAN: f64 = 300.0;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static KEYS: RefCell<Option<Option<(Retained<AnyObject>, u64)>>> = const { RefCell::new(None) };
    static WARM: RefCell<Option<Option<Retained<AnyObject>>>> = const { RefCell::new(None) };
    static FAST: Cell<bool> = const { Cell::new(false) };
    static PLAYING: Cell<bool> = const { Cell::new(false) };
    static FULL_RATE: Cell<bool> = const { Cell::new(false) };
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
    unsafe impl NSApplicationDelegate for Hub {
        // Opening Rim shows the panel, every time. The icon may be hidden, by a full menu bar or behind the camera, and
        // then this is the only way to the settings and the power button. Starting by itself at login stays quiet.
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _n: &NSNotification) { if !at_login() { with(|a| a.welcome = true); } }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopened(&self, _a: &NSApplication, _seen: bool) -> bool { with(|a| a.open_panel()); false }
    }
    impl Hub {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _s: Option<&AnyObject>) {
            let e = NSApplication::sharedApplication(mtm()).currentEvent();
            let second = e.is_some_and(|e| matches!(e.r#type(), NSEventType::RightMouseDown | NSEventType::RightMouseUp) || e.modifierFlags().contains(NSEventModifierFlags::Control));
            if !second { with(|a| a.toggle_panel()); return; }
            // A plain menu of the system's own, so there is a way out even if the panel is not answering.
            let Some(Some(b)) = with(|a| { a.close_panel(); a.mac.item.button(mtm()) }) else { return };
            let menu = NSMenu::new(mtm());
            let quit = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm()), ns_string!("Quit Rim"), Some(sel!(quit:)), ns_string!("")) };
            unsafe { quit.setTarget(Some(self)) };
            menu.addItem(&quit);
            menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(0.0, b.bounds().size.height + 6.0), Some(&b));
        }
        #[unsafe(method(quit:))]
        fn quit(&self, _s: Option<&AnyObject>) { with(|a| a.shutdown()); sys::leave_now(0) }
        #[unsafe(method(slow:))]
        fn slow(&self, _t: Option<&AnyObject>) { with(|a| a.slow()); }
        #[unsafe(method(fast:))]
        fn fast(&self, t: &NSTimer) {
            if !with(|a| a.fast()).unwrap_or(false) { t.invalidate(); FAST.set(false); }
        }
        #[unsafe(method(woke:))]
        fn woke(&self, _n: Option<&AnyObject>) { with(|a| a.restart_trackpads()); }
        #[unsafe(method(quitting:))]
        fn quitting(&self, _n: Option<&AnyObject>) { with(|a| a.shutdown()); sys::leave_now(0) }
    }
);

/// Where a surface rests, and the springs that carry it there.
struct Pose {
    home: NSRect,
    glass: NSRect,
    radius: f64,
    /// Where it comes in from, and which way it gives when a slide runs past the end.
    enter: (f64, f64),
    along: (f64, f64),
    shown: Spring,
    push: Spring,
    tall: Spring,
    /// Take the window off the screen once it has faded.
    leaves: bool,
}

/// A borderless window with system glass behind a transparent web view.
struct Surface { win: Retained<Glass>, glass: Retained<NSView>, web: Retained<WKWebView>, pose: Pose }

/// People who turned on Reduce motion get none of the gliding.
pub fn still() -> bool { NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() }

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
        FULL_RATE.set(full_rate(&*unsafe { cfg.preferences() }));
        let web = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(m), rect, &cfg) };
        let fill = NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
        web.setAutoresizingMask(fill);
        unsafe {
            let _: () = msg_send![&*web, setValue: &*NSNumber::new_bool(false), forKey: ns_string!("drawsBackground")];
            // An invisible page is put to sleep, and would miss the start of a slide while waking up.
            if responds(&web, sel!(_setWindowOcclusionDetectionEnabled:)) { let _: () = msg_send![&*web, _setWindowOcclusionDetectionEnabled: false]; }
            web.loadHTMLString_baseURL(&NSString::from_str(&page(html)), None);
        }
        let root = NSView::initWithFrame(NSView::alloc(m), rect);
        root.setWantsLayer(true);
        root.addSubview(&glass);
        root.addSubview(&web);
        win.setContentView(Some(&root));
        let pose = Pose { home: rect, glass: rect, radius: RADIUS, enter: (0.0, 0.0), along: (0.0, 0.0), shown: Spring::new(0.0, 30.0, 0.8), push: Spring::new(0.0, 32.0, 0.55), tall: Spring::new(size.height, 28.0, 0.9), leaves: false };
        Surface { win, glass, web, pose }
    }

    fn js(&self, name: &str, arg: &Value) {
        // JSON is valid JavaScript, and nothing here comes from outside the app.
        let s = NSString::from_str(&format!("window.rim&&rim.{name}({arg})"));
        unsafe { self.web.evaluateJavaScript_completionHandler(&s, None) };
    }

    /// Give it a place to be. If it is already on screen somewhere else, it arrives again rather than teleporting.
    fn place(&mut self, home: NSRect, glass: NSRect, radius: f64, enter: (f64, f64), along: (f64, f64)) {
        let p = &mut self.pose;
        let same = p.home == home && p.glass == glass;
        if !same { p.shown.at = p.shown.at.min(0.3); p.push.jump(0.0); }
        (p.home, p.glass, p.radius, p.enter, p.along) = (home, glass, radius, enter, along);
        p.tall.jump(home.size.height);
        self.put();
    }
    fn arrive(&mut self) {
        let p = &mut self.pose;
        p.shown.feel(30.0, 0.76);
        p.shown.to = 1.0;
        if still() { p.shown.jump(1.0); self.put(); }
    }
    fn leave(&mut self) {
        let p = &mut self.pose;
        p.shown.feel(24.0, 1.0);
        p.shown.to = 0.0;
        p.push.to = 0.0;
        if still() { p.shown.jump(0.0); self.put(); }
    }
    /// Grow or shrink from the top edge.
    fn grow(&mut self, h: f64) {
        let p = &mut self.pose;
        p.home.origin.y += p.home.size.height - h;
        p.home.size.height = h;
        p.tall.to = h;
        if p.shown.to == 0.0 || still() { p.tall.jump(h); }
        self.put();
    }
    fn moving(&self) -> bool { let p = &self.pose; !(p.shown.resting() && p.push.resting() && p.tall.resting()) }
    fn tick(&mut self, dt: f64) {
        if !self.moving() { return; }
        for s in [&mut self.pose.shown, &mut self.pose.push, &mut self.pose.tall] { s.step(dt); }
        self.put();
    }
    /// Draw the springs' positions.
    fn put(&self) {
        let p = &self.pose;
        let (away, h) = (1.0 - p.shown.at, p.tall.at);
        let mut f = p.home;
        f.origin.x += p.enter.0 * away + p.along.0 * p.push.at;
        f.origin.y += p.home.size.height - h + p.enter.1 * away + p.along.1 * p.push.at;
        f.size.height = h;
        let mut g = p.glass;
        if p.radius != FAN { g.size.height = h; }
        if p.radius == FAN {
            // The fan opens out of its corner.
            let r = FAN * (0.72 + 0.28 * p.shown.at);
            let (cx, cy) = (g.origin.x + FAN, g.origin.y + FAN);
            g = rect(cx - r, cy - r, r * 2.0, r * 2.0);
            self.shape(f, g, r);
        } else if self.win.frame().size != f.size || self.glass.frame().size != g.size {
            self.shape(f, g, p.radius);
        } else {
            self.win.setFrameOrigin(f.origin);
        }
        self.win.setAlphaValue((p.shown.at * 1.25).clamp(0.0, 1.0));
        // Gone from sight is gone: the keyboard goes back to the app behind without waiting for the spring.
        if p.leaves && p.shown.to == 0.0 && p.shown.at < 0.03 { self.win.orderOut(None); }
    }

    fn shape(&self, frame: NSRect, glass: NSRect, radius: f64) {
        self.win.setFrame_display(frame, false);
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
struct Mac { /// The clipboard's count when ⌘C was sent, and when that was.
    copying: Option<(isize, f64)>, edits: Vec<String>, hud: Surface, item: Retained<NSStatusItem>, awake: Option<Child>, scroll_rest: f32, hud_kind: String, moving: Option<(Arc<sys::Window>, sys::Rect, sys::Rect)> }

impl Platform for Mac {
    fn get(&mut self, c: Control) -> Option<f32> { sys::get_level(c) }
    fn set(&mut self, c: Control, v: f32) { sys::set_level(c, v) }
    fn step(&mut self, c: Control, dir: i32) {
        if c == Control::Track { media(if dir > 0 { 17 } else { 18 }) } else { sys::step(c, dir) }
    }
    fn end(&mut self, _c: Control) { sys::release_keys() }
    fn window_slot(&mut self) -> Option<usize> {
        sys::land();
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let w = sys::Window::front(app.processIdentifier())?;
        let f = w.frame()?;
        let s = screen_of(f)?;
        self.moving = Some((Arc::new(w), f, s));
        Some(slot_of((f.x - s.x) / s.w, f.w / s.w, f.h / s.h))
    }
    fn window(&mut self, slot: Option<usize>) -> bool {
        let Some((w, was, s)) = &self.moving else { return false };
        sys::carry(w, match slot {
            Some(i) => { let (x, share) = SLOTS[i]; sys::Rect { x: s.x + s.w * x, y: s.y, w: s.w * share, h: s.h } }
            None => *was,
        }, !still())
    }
    fn output(&mut self, dir: i32) -> Option<String> { sys::next_output(dir) }
    fn icon(&mut self, c: Control) -> Option<&'static str> { (c == Control::Volume && sys::on_headphones()).then_some("headphones") }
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
            "output" => Some(sys::next_output(1).unwrap_or("No other output".into())),
            "screenoff" => spawn("/usr/bin/pmset", &["displaysleepnow"], "Screen off"),
            "emoji" => { sys::emoji(); Some("Emoji".into()) }
            "copy" | "paste" if !sys::trusted() => { self.edits.push(format!("{id}, but no Accessibility access")); Some("Needs Accessibility".into()) }
            "copy" | "paste" => {
                if self.edits.len() > 8 { self.edits.clear(); }
                if id == "copy" { self.copying = Some((NSPasteboard::generalPasteboard().changeCount(), sys::now())); } else { self.edits.push("paste sent".into()); }
                // The open panel has the keyboard, but the text is in the app behind it.
                let behind = NSApplication::sharedApplication(mtm()).keyWindow().and_then(|_| NSWorkspace::sharedWorkspace().frontmostApplication());
                sys::edit(id == "paste", behind.map(|a| a.processIdentifier()));
                Some(if id == "paste" { "Paste" } else { "Copy" }.into())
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
        if kind == "hide" { self.hud.leave(); self.hud_kind = kind; return; }
        self.hud.pose.push.to = if still() { 0.0 } else { msg["push"].as_f64().unwrap_or(0.0) * 14.0 };
        let place = format!("{kind}{}{}", msg["edge"].as_str().unwrap_or(""), msg["corner"].as_str().unwrap_or(""));
        if place != self.hud_kind {
            if let Some(s) = screen() { place_hud(&mut self.hud, &kind, &msg, s); }
            self.hud_kind = place;
            self.hud.arrive();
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
/// Read Night Shift, or set it. 0 is off. None if this Mac cannot do it.
pub fn warmth(set: Option<f32>) -> Option<f32> {
    WARM.with_borrow_mut(|w| {
        let client = w.get_or_insert_with(|| {
            sys::load("/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness");
            let c = AnyClass::get(c"CBBlueLightClient")?;
            let can: bool = unsafe { msg_send![c, respondsToSelector: sel!(supportsBlueLightReduction)] };
            if can { let ok: bool = unsafe { msg_send![c, supportsBlueLightReduction] }; if !ok { return None; } }
            let client: Option<Retained<AnyObject>> = unsafe { msg_send![c, new] };
            let all = [sel!(setStrength:commit:), sel!(setEnabled:), sel!(getStrength:), sel!(getBlueLightStatus:)];
            client.filter(|c| all.into_iter().all(|s| responds(c, s)))
        }).as_ref()?;
        let on = || {
            // Two flags first, active and enabled; the schedule after them is of no interest here.
            let mut status = [0u8; 128];
            let _: bool = unsafe { msg_send![&**client, getBlueLightStatus: status.as_mut_ptr() as *mut std::ffi::c_void] };
            status[1] != 0
        };
        match set {
            Some(v) if v < 0.01 => { if on() { let _: bool = unsafe { msg_send![&**client, setEnabled: false] }; } }
            Some(v) => {
                let _: bool = unsafe { msg_send![&**client, setStrength: v, commit: true] };
                if !on() { let _: bool = unsafe { msg_send![&**client, setEnabled: true] }; }
            }
            None => {
                let mut v = 0f32;
                if on() { let _: bool = unsafe { msg_send![&**client, getStrength: &mut v as *mut f32] }; }
                return Some(v);
            }
        }
        set
    })
}

/// WebKit holds pages to 60 frames a second, which shows on a 120 Hz screen. Returns whether that could be lifted.
fn full_rate(prefs: &WKPreferences) -> bool {
    let c = class!(WKPreferences);
    if !unsafe { msg_send![c, respondsToSelector: sel!(_features)] } || !responds(prefs, sel!(_setEnabled:forFeature:)) { return false; }
    let all: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![c, _features] };
    let Some(all) = all else { return false };
    let hit = all.iter().find(|f| { let k: Option<Retained<NSString>> = unsafe { msg_send![&**f, key] }; k.is_some_and(|k| k.to_string() == "PreferPageRenderingUpdatesNear60FPSEnabled") });
    if let Some(f) = &hit { let _: () = unsafe { msg_send![prefs, _setEnabled: false, forFeature: &**f] }; }
    hit.is_some()
}

/// The accent colour from System Settings, as the pages write it.
fn accent() -> Option<String> {
    let c = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(format!("#{:02x}{:02x}{:02x}", b(c.redComponent()), b(c.greenComponent()), b(c.blueComponent())))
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

fn place_hud(hud: &mut Surface, kind: &str, msg: &Value, s: NSRect) {
    let (x, y, w, h) = (s.origin.x, s.origin.y, s.size.width, s.size.height);
    let gap = 14.0;
    if kind == "fan" {
        let c = msg["corner"].as_str().unwrap_or("tl");
        let (right, top) = (c.ends_with('r'), c.starts_with('t'));
        // A full disc centred on the screen's corner; the window clips it to a quarter.
        let win = rect(if right { x + w - FAN } else { x }, if top { y + h - FAN } else { y }, FAN, FAN);
        let glass = rect(if right { 0.0 } else { -FAN }, if top { 0.0 } else { -FAN }, FAN * 2.0, FAN * 2.0);
        return hud.place(win, glass, FAN, (0.0, 0.0), (0.0, 0.0));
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
    let (enter, along) = match edge {
        "left" => ((-22.0, 0.0), (0.0, 1.0)),
        "right" => ((22.0, 0.0), (0.0, 1.0)),
        "bottom" => ((0.0, -22.0), (1.0, 0.0)),
        _ => ((0.0, 22.0), (1.0, 0.0)),
    };
    hud.place(r, rect(0.0, 0.0, ww, hh), RADIUS, enter, along);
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
    last_fast: f64,
    /// The accent colour the pages were last told, and how the last slide was drawn.
    dressed: Option<Option<String>>,
    drawn: String,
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

fn trackpad_setting(name: &str) -> &'static str {
    let on = [ns_string!("com.apple.AppleMultitouchTrackpad"), ns_string!("com.apple.driver.AppleBluetoothMultitouch.trackpad")].into_iter()
        .filter_map(|d| NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(d))).any(|u| u.integerForKey(&NSString::from_str(name)) != 0);
    if on { "on" } else { "off" }
}
fn icon_window(item: &NSStatusItem) -> Option<Retained<NSWindow>> { item.button(mtm())?.window() }

/// macOS says so in the event that starts the app.
fn at_login() -> bool {
    let code = |s: &[u8; 4]| u32::from_be_bytes(*s);
    let Some(e) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
    let id: u32 = unsafe { msg_send![&*e, eventID] };
    let why: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![&*e, paramDescriptorForKeyword: code(b"prdt")] };
    id == code(b"oapp") && why.is_some_and(|d| d.enumCodeValue() == code(b"lgit"))
}

impl App {
    fn on_frame(&mut self, f: sys::Frame) {
        if self.open && !f.mouse && (f.time - self.last_sent > 0.012 || f.contacts.is_empty()) {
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
        // With tap to click, macOS clicks for each tap, sometimes only once the next has begun. In a place with a job
        // that click would take the selection away just before it is copied.
        let ours = self.c.owns_click(f.time);
        if f.contacts.is_empty() && ours { sys::drop_clicks_until(f.time + 0.35); }
        if !f.contacts.is_empty() && !ours { sys::drop_clicks_until(0.0); }
        if let (true, Some((c, v))) = (self.open, self.c.live()) {
            // Only what is changing, and what it was just set to: asking the Mac for every level takes too long here.
            self.panel.js("levels", &if c == Control::Timer { json!({"timer": v * 60.0}) } else { json!({serde_json::to_value(c).unwrap().as_str().unwrap(): v}) });
        }
        self.speed_up();
    }

    fn speed_up(&mut self) {
        if self.busy() && !FAST.get() {
            FAST.set(true);
            self.last_fast = sys::now();
            timer(&self.hub, 1.0 / 120.0, sel!(fast:));
        }
    }

    fn busy(&self) -> bool { self.c.busy() || self.mac.hud.moving() || self.panel.moving() || self.mac.copying.is_some() }
    fn fast(&mut self) -> bool {
        let t = sys::now();
        let dt = t - std::mem::replace(&mut self.last_fast, t);
        self.c.tick(t, &mut self.mac);
        self.see_copy(t);
        self.mac.hud.tick(dt);
        self.panel.tick(dt);
        if self.open && self.c.fading() && t - self.last_sent > 0.03 { self.last_sent = t; self.send_levels(); }
        self.busy()
    }

    /// Tell both pages which colour to fill sliders with, when it changes.
    fn dress(&mut self) {
        let c = self.c.cfg.accent.then(accent).flatten();
        if self.dressed.as_ref() == Some(&c) { return; }
        for s in [&self.mac.hud, &self.panel] { s.js("accent", &json!(c)); }
        self.dressed = Some(c);
    }

    /// ⌘C says nothing when there was nothing to copy, so look whether the clipboard changed.
    fn see_copy(&mut self, t: f64) {
        let Some((count, _)) = self.mac.copying.filter(|(_, at)| t - at > 0.6) else { return };
        self.mac.copying = None;
        let changed = NSPasteboard::generalPasteboard().changeCount() != count;
        self.mac.edits.push(if changed { "copied" } else { "copy, but the clipboard did not change" }.into());
        if !changed { self.c.toast(&mut self.mac, t, "copy", "Nothing copied"); }
    }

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
        if n != self.displays { self.displays = n; sys::look_for_monitor(); sys::dim_again(); }
        self.dress();
        if std::mem::take(&mut self.welcome) { self.open_panel(); }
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
        sys::settle();
        sys::undim();
        if self.dirty { self.save(); }
        if let Some(mut c) = self.mac.awake.take() { let _ = c.kill(); }
    }

    fn check(&mut self) -> String {
        let mut lines = vec![format!("Rim {}", env!("CARGO_PKG_VERSION"))];
        lines.extend(health(self.devices));
        lines.push(format!("ok   Full frame rate: {}", if FULL_RATE.get() { "on" } else { "held at 60" }));
        lines.push(format!("ok   Last slide: {}", if self.drawn.is_empty() { "none yet" } else { &self.drawn }));
        lines.push(format!("{} Panel and HUD pages", if self.pages == [true; 2] { "ok  " } else { "FAIL" }));
        lines.push(format!("     Double taps: corners {:?}, edges {:?}", self.c.cfg.corners, self.c.cfg.edge_taps));
        lines.push(format!("     Tap to click {}, dragging {}, on {}, only while holding {:?}, edge {:.2}, area {:.2}", trackpad_setting("Clicking"), trackpad_setting("Dragging"), self.c.cfg.on, self.c.cfg.require, self.c.cfg.width, self.c.cfg.area));
        lines.push(format!("     Copy and paste: {}", if self.mac.edits.is_empty() { "not used yet".into() } else { self.mac.edits.join("; ") }));
        lines.push("     Latest touches near the rim, from the bottom left:".into());
        if self.c.engine.log.is_empty() { lines.push("       none".into()); }
        for l in &self.c.engine.log { lines.push(format!("       {l}")); }
        let icon = icon_window(&self.mac.item);
        let seen = icon.as_ref().is_some_and(|w| w.screen().is_some() && w.occlusionState().contains(NSWindowOcclusionState::Visible));
        lines.push(format!("{} Menu bar icon: {:?}", if seen { "ok  " } else { "FAIL" }, icon.map(|w| w.frame())));
        if let Some(c) = last_crash() { lines.push(format!("Last crash:\n{c}")); }
        lines.join("\n")
    }

    fn levels(&mut self) -> Value {
        let l = |c| sys::get_level(c);
        json!({"volume": l(Control::Volume), "brightness": l(Control::Brightness), "keylight": l(Control::Keylight), "mic": l(Control::Mic), "warmth": l(Control::Warmth), "dim": l(Control::Dim)})
    }
    fn send_levels(&mut self) { let l = self.levels(); self.panel.js("levels", &l); }
    fn send_state(&mut self) {
        let login: Option<isize> = login_service().map(|s| unsafe { msg_send![&*s, status] });
        let mut levels = self.levels();
        // Some devices round what they are given. Under a finger, the finger is right.
        if let Some((c, v)) = self.c.live() { if c.is_level() { levels[serde_json::to_value(c).unwrap().as_str().unwrap()] = json!(v); } }
        let v = json!({
            "config": self.c.cfg, "levels": levels, "layer": self.c.layer(), "timer": self.c.timer_left(sys::now()),
            "awake": self.mac.awake.is_some(), "trusted": sys::trusted(), "login": login == Some(1),
            "app": {"bundle": self.front.0, "name": self.front.1}, "trackpad": sys::has_trackpad(), "build": env!("CARGO_PKG_VERSION"), "room": self.room(),
        });
        self.panel.js("state", &v);
    }

    fn message(&mut self, m: Value) {
        let t = sys::now();
        let text = |k: &str| m[k].as_str().unwrap_or("").to_string();
        match m["op"].as_str().unwrap_or("") {
            "ready" => { self.pages[(m["from"] == "hud") as usize] = true; self.dressed = None; self.dress(); }
            "drawn" => {
                self.drawn = format!("{} frames a second, {} ms behind", m["fps"], m["behind"]);
                if PLAYING.get() { println!("     Slider drawn at {}", self.drawn); }
                return;
            }
            "config" => {
                let Ok(cfg) = serde_json::from_value::<Config>(m["config"].clone()) else { return };
                self.c.cancel(t, &mut self.mac);
                self.c.cfg = cfg.sane();
                sys::MOUSE.store(self.c.cfg.mouse, std::sync::atomic::Ordering::Relaxed);
                self.dirty = true;
                self.dress();
                return; // the panel already shows what it sent
            }
            "run" => { self.c.run(&text("id"), t, &mut self.mac); self.speed_up(); }
            "scene" => { self.c.save_scene(&text("name"), &mut self.mac); self.dirty = true; }
            // Dragged in the panel itself, with the pointer.
            "level" => {
                let Ok(c) = serde_json::from_value::<Control>(m["control"].clone()) else { return };
                if !c.is_level() { return; }
                if m["start"] == true { sys::get_level(c); } // picks which screen to change
                sys::set_level(c, m["value"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32);
                return;
            }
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
            // Not through terminate: this runs inside a click on a page, and macOS would take the app apart around it.
            "quit" => { self.shutdown(); sys::leave_now(0) }
            _ => return,
        }
        self.send_state();
    }

    /// Grow downward from the menu bar.
    /// How tall the panel can be on the screen it opens on.
    fn room(&self) -> f64 {
        let screen = icon_window(&self.mac.item).and_then(|w| w.screen()).or_else(|| NSScreen::mainScreen(mtm()));
        screen.map_or(900.0, |s| s.visibleFrame().size.height - 14.0).clamp(400.0, 900.0)
    }
    fn size_panel(&mut self, h: f64) {
        let h = h.clamp(120.0, self.room());
        self.panel.grow(h);
        self.speed_up();
    }

    fn toggle_panel(&mut self) {
        if self.open { return self.close_panel(); }
        // The click that closed it, through the outside-click monitor, is also a click on the icon.
        if sys::now() - self.closed_at < 0.2 { return; }
        self.open_panel();
    }

    /// Under the icon, or in the top right corner if the icon is nowhere to be seen. Always on a screen.
    fn open_panel(&mut self) {
        if self.open { return; }
        let icon = icon_window(&self.mac.item);
        let Some(s) = icon.as_ref().and_then(|w| w.screen()).or_else(|| NSScreen::mainScreen(mtm())) else { return };
        let (v, h) = (s.visibleFrame(), self.panel.pose.home.size.height);
        let (right, top) = (v.origin.x + v.size.width, v.origin.y + v.size.height);
        let at = icon.filter(|w| w.screen().is_some()).map(|w| w.frame());
        let x = at.map_or(right, |i| i.origin.x + i.size.width / 2.0 - PANEL_W / 2.0).clamp(v.origin.x + 8.0, (right - PANEL_W - 8.0).max(v.origin.x + 8.0));
        let y = at.map_or(top, |i| i.origin.y.min(top)) - h - 6.0;
        self.panel.place(rect(x, y, PANEL_W, h), rect(0.0, 0.0, PANEL_W, h), RADIUS, (0.0, 14.0), (0.0, 0.0));
        self.front = front_app();
        self.c.set_app(&self.front.0);
        self.open = true;
        sys::WATCH.store(true, std::sync::atomic::Ordering::Relaxed);
        self.send_state();
        self.panel.js("opened", &json!(self.c.layer()));
        self.panel.win.setIgnoresMouseEvents(false);
        self.panel.win.makeKeyAndOrderFront(None);
        self.panel.arrive();
        self.speed_up();
    }

    fn close_panel(&mut self) {
        if !self.open { return; }
        self.open = false;
        self.closed_at = sys::now();
        sys::WATCH.store(false, std::sync::atomic::Ordering::Relaxed);
        // Out of the way at once, even while it is still fading.
        self.panel.win.setIgnoresMouseEvents(true);
        self.panel.leave();
        self.speed_up();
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
    for (name, c) in [("Volume", Control::Volume), ("Mic level", Control::Mic), ("Brightness", Control::Brightness), ("Key light", Control::Keylight), ("Warmth", Control::Warmth)] {
        match sys::get_level(c) {
            // Muted reads as zero. Writing that back would lose the level underneath.
            Some(v) if v == 0.0 => say(name, true, "zero or muted, left alone".into()),
            Some(v) => { sys::set_level(c, v); sys::settle(); let back = sys::get_level(c).unwrap_or(-1.0); say(name, (back - v).abs() < 0.02, format!("{v:.3}, {back:.3} after writing it back")); }
            None => say(name, false, "not found".into()),
        }
    }
    say("Outputs", true, format!("{:?}{}", sys::output_names(), if sys::on_headphones() { ", on headphones" } else { "" }));
    say("Extra dim", sys::can_dim(), String::new());
    say("Other monitor", true, match sys::monitor_brightness() { Some(v) => format!("answers, {v:.2}"), None => "none that answers".into() });
    let solid = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency();
    say("Glass", true, format!("{}{}", if glass_class().is_some() { "Liquid Glass" } else { "system blur" }, if solid { ", but Reduce transparency is on in System Settings, so it looks solid" } else { "" }));
    say("Motion", true, if still() { "off, because Reduce motion is on in System Settings" } else { "on" }.into());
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
/// For the self-test: where the panel and the menu bar icon are, from the top left, and whether the panel shows.
pub fn whereabouts() -> Option<(sys::Rect, sys::Rect, bool)> {
    let top = NSScreen::screens(mtm()).firstObject()?.frame().size.height;
    let flip = |r: NSRect| sys::Rect { x: r.origin.x, y: top - r.origin.y - r.size.height, w: r.size.width, h: r.size.height };
    with(|a| Some((flip(a.panel.win.frame()), flip(a.mac.item.button(mtm())?.window()?.frame()), a.panel.win.isVisible())))?
}

/// Two copies would both answer every slide. The one just opened wins: the other is asked to quit, and made to if it
/// does not. That is also what makes updating as simple as opening the new one.
fn take_over() {
    let Some(id) = NSBundle::mainBundle().bundleIdentifier() else { return };
    let me = std::process::id() as i32;
    let others: Vec<i32> = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).iter()
        .filter(|a| a.processIdentifier() != me).map(|a| { a.terminate(); a.processIdentifier() }).filter(|p| *p > 0).collect();
    for p in others {
        for _ in 0..30 { if !sys::signal(p, 0) { break; } std::thread::sleep(std::time::Duration::from_millis(50)); }
        if sys::signal(p, 0) { sys::signal(p, 9); }
    }
}

pub fn run(play: bool) {
    let m = mtm();
    take_over();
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
        b.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }

    let hud = Surface::new(&hub, include_str!("../../ui/hud.html"), NSSize::new(240.0, 56.0), 25);
    hud.win.setIgnoresMouseEvents(true);
    hud.win.setAlphaValue(0.0);
    PLAYING.set(play);
    hud.win.orderFrontRegardless();
    let mut panel = Surface::new(&hub, include_str!("../../ui/panel.html"), NSSize::new(PANEL_W, 420.0), 25);
    panel.win.setHasShadow(true);
    panel.pose.leaves = true;

    // A click anywhere else closes the panel. One on the icon is left to the icon: closing on the way down would have
    // it open again on the way up.
    let outside = RcBlock::new(|_: NonNull<NSEvent>| { with(|a| {
        let (p, icon) = (NSEvent::mouseLocation(), icon_window(&a.mac.item).map(|w| w.frame()));
        let on_icon = icon.is_some_and(|i| (i.origin.x..=i.origin.x + i.size.width).contains(&p.x) && (i.origin.y..=i.origin.y + i.size.height).contains(&p.y));
        if !on_icon { a.close_panel(); }
    }); });
    let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown, &outside);

    let first = !play && !config_path().exists();
    let c = Controller::new(if play { crate::play::config() } else { load_config() });
    sys::MOUSE.store(c.cfg.mouse, std::sync::atomic::Ordering::Relaxed);
    let mac = Mac { copying: None, edits: vec![], hud, item, awake: None, scroll_rest: 0.0, hud_kind: "hide".into(), moving: None };
    let mut a = App { c, mac, panel, hub: hub.clone(), open: false, closed_at: -1.0, dirty: first, devices: 0, displays: 0, pages: [false; 2], last_touch: 0.0, beat: 0, welcome: first || play, last_sent: 0.0, last_fast: 0.0, dressed: None, drawn: String::new(), front: Default::default(), _monitor: monitor };
    a.devices = sys::start_trackpads(|f| { with(|a| a.on_frame(f)); });
    APP.set(Some(a));
    app.setDelegate(Some(ProtocolObject::from_ref(&*hub)));

    unsafe {
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(&hub, sel!(woke:), Some(NSWorkspaceDidWakeNotification), None);
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&hub, sel!(quitting:), Some(NSApplicationWillTerminateNotification), None);
    }
    timer(&hub, 1.0, sel!(slow:));
    if play {
        println!("     Full frame rate: {}", if FULL_RATE.get() { "on" } else { "held at 60" });
        std::thread::spawn(crate::play::go);
    }
    app.run();
}
