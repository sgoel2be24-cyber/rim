//! `Rim --play <folder>`: made-up fingers through the real app, with a picture at each point.
//! It checks what the Mac did, not what Rim meant to do. Used on GitHub's Macs, which have no trackpad.
use crate::sys::{self, Frame, Point, Rect, Window};
use objc2_app_kit::NSWorkspace;
use rim_core::{Config, Contact, Control};
use std::cell::Cell;
use std::collections::HashMap;
use std::process::Command;
use std::time::Duration;

/// The defaults, with the window on the bottom edge, and the two new controls these Macs can show.
pub fn config() -> Config {
    let mut c = Config::default();
    c.layers[0].edges = [Control::Dim, Control::Volume, Control::Output, Control::Window];
    c.edge_taps = ["copy", "paste", "none", "none"].map(String::from);
    c
}

fn wait(ms: u64) { std::thread::sleep(Duration::from_millis(ms)) }

// A trackpad reports on a clock of its own. Sleeping 10 ms at a time does not: on a busy Mac each sleep runs
// long, and a quick tap turns into a slow press. So every report has a due time, and carries that time.
thread_local! { static DUE: Cell<f64> = const { Cell::new(0.0) }; }
fn touch(at: Option<(f32, f32)>) {
    let now = sys::now();
    let due = if now - DUE.get() > 0.06 { now } else { DUE.get() };
    let contacts = at.iter().map(|&(x, y)| Contact { id: 1, x, y }).collect();
    sys::send(Frame { contacts, time: due, aspect: 1.6, mouse: false });
    DUE.set(due + 0.01);
    let left = due + 0.01 - sys::now();
    if left > 0.0 { std::thread::sleep(Duration::from_secs_f64(left)); }
}
fn slide(a: (f32, f32), b: (f32, f32)) {
    for i in 0..=40 { let k = i as f32 / 40.0; touch(Some((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k))); }
}
/// Up and down along an edge for a while, the way a hand does it.
fn sway(x: f32, mid: f32, reach: f32, turns: f32) {
    let n = (turns * 120.0) as i32;
    for i in 0..=n { touch(Some((x, mid + reach * (i as f32 / 120.0 * std::f32::consts::TAU).sin()))); }
}
fn rest(at: (f32, f32), ms: u64) { for _ in 0..ms / 10 { touch(Some(at)); } }
fn lift() { touch(None); wait(700); }
fn double_tap(at: (f32, f32)) {
    let start = sys::now();
    let mut held = [0.0; 2];
    for h in &mut held { let t = sys::now(); rest(at, 50); *h = sys::now() - t; touch(None); wait(70); }
    println!("     Taps of {:.0} and {:.0} ms, {:.0} ms in all", held[0] * 1000.0, held[1] * 1000.0, (sys::now() - start) * 1000.0);
    wait(700);
}

/// Processor time used so far by Rim and by each of its pages, in seconds.
fn effort() -> HashMap<i32, f64> {
    let out = Command::new("/bin/ps").args(["-axo", "pid=,time=,comm="]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    out.lines().filter(|l| l.ends_with("/Rim") || l.contains("com.apple.WebKit")).filter_map(|l| {
        let mut words = l.split_whitespace();
        let pid = words.next()?.parse().ok()?;
        Some((pid, words.next()?.split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.parse::<f64>().ok()?))?))
    }).collect()
}
/// The share of one processor used since then. Processes that have come or gone meanwhile do not count.
fn share(t: f64, then: &HashMap<i32, f64>) -> f64 {
    effort().iter().filter_map(|(p, now)| Some(now - then.get(p)?)).sum::<f64>() / (sys::now() - t) * 100.0
}

/// Take a picture, keeping the finger where it is meanwhile.
fn picture(folder: &str, name: &str, finger: Option<(f32, f32)>) {
    let Ok(mut p) = Command::new("/usr/sbin/screencapture").args(["-x", &format!("{folder}/{name}.png")]).spawn() else { return };
    while matches!(p.try_wait(), Ok(None)) { if finger.is_some() { touch(finger) } else { wait(10) } }
}

/// Hold the top left corner, point at a slice of the wheel, and let go.
fn wheel(slice: usize, photo: Option<&str>) {
    let from = (0.04, 0.96);
    let turn = (slice as f32 + 0.5) / config().fan.len() as f32 * std::f32::consts::FRAC_PI_2;
    let to = (from.0 + 0.4 * turn.cos() / 1.6, from.1 - 0.4 * turn.sin());
    rest(from, 500);
    slide(from, to);
    rest(to, 300);
    if let Some(folder) = photo { picture(folder, "wheel", Some(to)); }
    lift();
}

fn window() -> Option<Rect> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Window::front(app.processIdentifier())?.frame()
}

pub fn go() {
    let folder = std::env::args().skip_while(|a| a != "--play").nth(1).unwrap_or_else(|| ".".into());
    let _ = std::fs::create_dir_all(&folder);
    let mut failed = 0;
    let mut say = |name: &str, ok: bool, more: String| { failed += !ok as i32; println!("{} {name}: {more}", if ok { "ok  " } else { "FAIL" }); };
    let volume = || sys::get_level(Control::Volume).unwrap_or(-1.0);
    let order = config().fan;
    let find = |what: &str| order.iter().position(|a| a == what).unwrap();
    sys::prompt();
    wait(5000);
    if std::env::args().any(|a| a == "menu") {
        let Some((_, icon, _)) = sys::ask_main(crate::mac::whereabouts).flatten() else { sys::leave_now(1) };
        sys::click(Point { x: icon.x + icon.w / 2.0, y: icon.y + icon.h / 2.0 }, true);
        wait(600);
        picture(&folder, "menu", None);
        sys::click(Point { x: icon.x + 30.0, y: icon.y + icon.h + 17.0 }, false);
        wait(3000);
        println!("FAIL The menu quits Rim: still running");
        sys::leave_now(1);
    }
    picture(&folder, "panel", None);
    let (t, e) = (sys::now(), effort());
    wait(3000);
    println!("     At rest, Rim uses {:.1}% of one processor", share(t, &e));

    let was = volume();
    sys::set_level(Control::Volume, 0.3);
    let end = (0.97, 0.6);
    slide((0.97, 0.25), end);
    picture(&folder, "volume", Some(end));
    lift();
    sys::settle();
    say("Right edge turns the volume up", volume() > 0.6, format!("0.30 to {:.2}", volume()));
    // The app prints how evenly it drew this one.
    let (t, e) = (sys::now(), effort());
    sway(0.97, 0.5, 0.2, 2.0);
    println!("     Sliding uses {:.0}%, for {:.2} s", share(t, &e), sys::now() - t);
    lift();
    wait(900);
    sys::set_level(Control::Volume, 0.8);
    let end = (0.97, 0.95);
    slide((0.97, 0.5), end);
    rest(end, 200);
    picture(&folder, "full", Some(end));
    lift();
    sys::settle();
    say("And stops at the top", volume() > 0.99, format!("{:.2}", volume()));
    sys::set_level(Control::Volume, 0.7);
    sys::settle();
    let loud = volume();
    double_tap((0.96, 0.96));
    say("Top right double tap mutes", volume() == 0.0, format!("{loud:.2} to {:.2}", volume()));
    double_tap((0.96, 0.96));
    say("And again brings it back", (volume() - loud).abs() < 0.02, format!("{:.2}", volume()));
    sys::stray_key();
    double_tap((0.96, 0.96));
    say("Not right after a key", (volume() - loud).abs() < 0.02, format!("{:.2}", volume()));
    let at = Point { x: 200.0, y: 300.0 };
    for _ in 0..2 { touch(Some((0.96, 0.96))); sys::button(at, true); rest((0.96, 0.96), 60); sys::button(at, false); rest((0.96, 0.96), 20); touch(None); wait(70); }
    wait(700);
    say("Nor when the corner is clicked", (volume() - loud).abs() < 0.02, format!("{:.2}", volume()));
    sys::set_level(Control::Volume, was);

    let (outputs, first) = (sys::output_names(), sys::output_name());
    let end = (0.55, 0.97);
    slide((0.3, 0.97), end);
    rest(end, 200);
    picture(&folder, "output", Some(end));
    lift();
    let there = sys::output_name();
    slide((0.55, 0.97), (0.3, 0.97));
    lift();
    let back = sys::output_name();
    say("Top edge switches the output, and back", outputs.len() < 2 || (there != first && back == first), format!("{first:?} to {there:?} to {back:?}"));

    slide((0.03, 0.8), (0.03, 0.3));
    lift();
    let dark = sys::picture_top().unwrap_or(-1.0);
    slide((0.03, 0.3), (0.03, 0.9));
    lift();
    let back = sys::picture_top().unwrap_or(-1.0);
    say("Left edge dims past the end, and back", (0.15..0.7).contains(&dark) && back > 0.98, format!("{dark:.2}, then {back:.2}"));

    if let Some(was) = sys::get_level(Control::Warmth) {
        let set = |v: f32| { sys::set_level(Control::Warmth, v); sys::settle(); wait(300); sys::get_level(Control::Warmth).unwrap_or(-1.0) };
        let (warm, cool) = (set(0.5), set(0.0));
        set(was);
        say("Warmth goes on and off", (warm - 0.5).abs() < 0.05 && cool == 0.0, format!("{was:.2} to {warm:.2} to {cool:.2}"));
    }

    let before = window();
    let end = (0.95, 0.03);
    slide((0.2, 0.03), end);
    picture(&folder, "window", Some(end));
    lift();
    let after = window();
    let moved = matches!((before, after), (Some(b), Some(a)) if a.x > b.x + 50.0 && a.w < 500.0);
    say("Bottom edge moves the window", moved, format!("{before:?} to {after:?}"));
    *sys::GLIDE.lock().unwrap() = (0, 0);
    wheel(find("snapback"), None);
    wait(1500);
    // Rim counts the steps itself: asking the app where its window is would slow down the glide being measured.
    let (steps, slowest) = *sys::GLIDE.lock().unwrap();
    let cut = steps > 1 && slowest > sys::TOO_SLOW;
    say("And glides there", crate::mac::still() || steps > 5 || cut, format!("{steps} steps, the slowest {slowest} ms{}", if cut { ", so the rest was skipped" } else if crate::mac::still() { ", with Reduce motion on" } else { "" }));
    if let (Some(w), Some(f)) = (NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|a| Window::front(a.processIdentifier())), window()) {
        let t = sys::now();
        for i in 1..=5 { w.set_frame(Rect { w: f.w + i as f64, ..f }); }
        println!("     This app takes {:.0} ms to change size", (sys::now() - t) * 200.0);
        w.set_frame(f);
    }
    say("Snap back returns it", before.is_some() && window() == before, format!("{:?}", window()));

    let theme = sys::is_dark();
    wheel(find("dark"), Some(&folder));
    wait(1500);
    picture(&folder, "dark", None);
    say("The wheel switches dark mode", sys::is_dark() != theme, format!("{theme:?} to {:?}", sys::is_dark()));
    wheel(find("dark"), None);
    say("And back", sys::is_dark() == theme, format!("{:?}", sys::is_dark()));

    // Every way of closing the panel, with a real mouse and keyboard, and then the app itself.
    let see = || sys::ask_main(crate::mac::whereabouts).flatten();
    let shown = || { wait(900); see().map(|s| s.2) };
    if let Some((panel, icon, open)) = see() {
        let on_icon = Point { x: icon.x + icon.w / 2.0, y: icon.y + icon.h / 2.0 };
        let outside = Point { x: 200.0, y: 300.0 };
        if !open { sys::click(on_icon, false); }
        say("The panel is open", shown() == Some(true), format!("{panel:?}"));
        sys::click(outside, false);
        say("A click outside closes it", shown() == Some(false), String::new());
        // Only when asked, because it writes in the document in front.
        let text = std::env::args().any(|a| a == "text");
        let (copy, paste) = ((0.04, 0.05), (0.96, 0.05));
        let board = || Command::new("/usr/bin/pbpaste").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let fill = |s: &str| { let _ = Command::new("/bin/sh").args(["-c", &format!("printf '{s}' | /usr/bin/pbcopy")]).status(); };
        if text {
            let held = |what: &str| { wait(400); println!("     Held {what}: {:#x}", sys::believed()); };
            held("before any shortcut");
            sys::select_all();
            held("after ⌘A");
            sys::careless_select_all();
            held("after a careless one");
            sys::just_key_up();
            held("once its key comes up bare");
            sys::command_up();
            held("once ⌘ itself comes up");
            fill("before");
            sys::select_all();
            wait(500);
            double_tap(copy);
            say("Bottom left double tap copies", board().starts_with("# Rim"), format!("{:?}", board().lines().next()));
            fill("Rim was here");
            double_tap(paste);
            fill("before");
            sys::select_all();
            wait(500);
            double_tap(copy);
            say("Bottom right double tap pastes", board() == "Rim was here", format!("{:?}", board().lines().next()));
            fill("On the edges too");
            double_tap((0.98, 0.5));
            fill("before");
            sys::select_all();
            wait(500);
            double_tap((0.02, 0.5));
            say("Right and left edge paste and copy", board() == "On the edges too", format!("{:?}", board().lines().next()));
            // Tap to click: macOS clicks for the first tap while the second is already down.
            fill("before");
            sys::select_all();
            wait(500);
            let (rim, there) = ((0.07, 0.5), Point { x: 200.0, y: 300.0 });
            rest(rim, 50);
            touch(None);
            wait(70);
            rest(rim, 20);
            sys::button(there, true);
            sys::button(there, false);
            rest(rim, 30);
            touch(None);
            wait(900);
            say("A click between the taps keeps the selection", board() == "On the edges too", format!("{:?}", board().lines().next()));
            fill("before");
            say("And no key stays held", sys::believed() == 0, format!("{:#x}", sys::believed()));
        }
        sys::click(on_icon, false);
        say("The icon opens it", shown() == Some(true), String::new());
        if text {
            double_tap(copy);
            say("Copying works with the panel open", board() == "On the edges too", format!("{:?}", board().lines().next()));
            say("And still no key is held", sys::believed() == 0, format!("{:#x}", sys::believed()));
        }
        sys::click(on_icon, false);
        say("The icon closes it", shown() == Some(false), String::new());
        sys::click(on_icon, false);
        wait(900);
        sys::press_for(on_icon, false, 600);
        say("So does a slow press on it", shown() == Some(false), String::new());
        sys::click(on_icon, false);
        wait(900);
        sys::escape();
        say("Escape closes it", shown() == Some(false), String::new());
        sys::click(on_icon, false);
        wait(900);
        let p = see().map_or(panel, |s| s.0);
        println!("     {failed} failed so far. Pressing the power button");
        sys::click(Point { x: p.x + p.w - 31.0, y: p.y + p.h - 27.0 }, false);
        wait(5000);
        // Still here, so it did not work. Say what the app is stuck on.
        println!("FAIL The power button quits Rim: still running after 5 s, main thread {}", if see().is_some() { "free" } else { "stuck" });
        if let Ok(o) = Command::new("/usr/bin/sample").args([&std::process::id().to_string(), "1", "-mayDie"]).output() {
            for l in String::from_utf8_lossy(&o.stdout).lines().skip_while(|l| !l.starts_with("Call graph")).take(70) { println!("     {}", l.chars().take(170).collect::<String>()); }
        }
    } else { say("The panel can be found", false, String::new()); }
    sys::leave_now(1);
}
