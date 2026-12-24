//! `Rim --play <folder>`: made-up fingers through the real app, with a picture at each point.
//! It checks what the Mac did, not what Rim meant to do. Used on GitHub's Macs, which have no trackpad.
use crate::sys::{self, Frame, Rect, Window};
use objc2_app_kit::NSWorkspace;
use rim_core::{Config, Contact, Control};
use std::process::Command;
use std::time::Duration;

/// The defaults, with the window on the bottom edge.
pub fn config() -> Config {
    let mut c = Config::default();
    c.layers[0].edges[3] = Control::Window;
    c
}

fn wait(ms: u64) { std::thread::sleep(Duration::from_millis(ms)) }

fn touch(at: Option<(f32, f32)>) {
    let contacts = at.iter().map(|&(x, y)| Contact { id: 1, x, y }).collect();
    sys::send(Frame { contacts, time: sys::now(), aspect: 1.6, mouse: false });
    wait(10);
}
fn slide(a: (f32, f32), b: (f32, f32)) {
    for i in 0..=40 { let k = i as f32 / 40.0; touch(Some((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k))); }
}
fn rest(at: (f32, f32), ms: u64) { for _ in 0..ms / 10 { touch(Some(at)); } }
fn lift() { touch(None); wait(700); }
fn double_tap(at: (f32, f32)) { for _ in 0..2 { rest(at, 50); touch(None); wait(70); } wait(700); }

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
    wait(5000);
    picture(&folder, "panel", None);

    let was = volume();
    sys::set_level(Control::Volume, 0.3);
    let end = (0.97, 0.6);
    slide((0.97, 0.25), end);
    picture(&folder, "volume", Some(end));
    lift();
    say("Right edge turns the volume up", volume() > 0.6, format!("0.30 to {:.2}", volume()));
    let loud = volume();
    double_tap((0.96, 0.96));
    say("Top right double tap mutes", volume() == 0.0, format!("{loud:.2} to {:.2}", volume()));
    double_tap((0.96, 0.96));
    say("And again brings it back", (volume() - loud).abs() < 0.02, format!("{:.2}", volume()));
    sys::set_level(Control::Volume, was);

    let before = window();
    let end = (0.95, 0.03);
    slide((0.2, 0.03), end);
    picture(&folder, "window", Some(end));
    lift();
    let after = window();
    let moved = matches!((before, after), (Some(b), Some(a)) if a.x > b.x + 50.0 && a.w < 500.0);
    say("Bottom edge moves the window", moved, format!("{before:?} to {after:?}"));
    wheel(find("snapback"), None);
    say("Snap back returns it", before.is_some() && window() == before, format!("{:?}", window()));

    let theme = sys::is_dark();
    wheel(find("dark"), Some(&folder));
    wait(1500);
    picture(&folder, "dark", None);
    say("The wheel switches dark mode", sys::is_dark() != theme, format!("{theme:?} to {:?}", sys::is_dark()));
    wheel(find("dark"), None);
    say("And back", sys::is_dark() == theme, format!("{:?}", sys::is_dark()));
    std::process::exit(failed);
}
