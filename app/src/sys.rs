//! Plain C interfaces: trackpad frames, haptics, sound, brightness and synthetic input.
//! Private frameworks are opened at run time, so a missing one disables a feature instead of the app.
#![allow(non_upper_case_globals, non_snake_case)]
use rim_core::{ddc, Contact, Control, Mods, Sides};
use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub type Ref = *mut c_void;

#[repr(C)] #[derive(Clone, Copy)] pub struct Point { pub x: f64, pub y: f64 }

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(r: Ref);
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    fn CFMachPortCreateRunLoopSource(alloc: Ref, port: Ref, order: isize) -> Ref;
    fn CFRunLoopGetMain() -> Ref;
    fn CFRunLoopAddSource(rl: Ref, src: Ref, mode: Ref);
    static kCFRunLoopCommonModes: Ref;
    fn CFStringCreateWithCString(alloc: Ref, s: *const c_char, encoding: u32) -> Ref;
    fn CFEqual(a: Ref, b: Ref) -> u8;
    fn CFDataGetBytePtr(d: Ref) -> *const u8;
}

type TapFn = extern "C" fn(Ref, u32, Ref, Ref) -> Ref;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(src: Ref) -> Ref;
    fn CGEventGetLocation(e: Ref) -> Point;
    fn CGEventCreateKeyboardEvent(src: Ref, key: u16, down: bool) -> Ref;
    fn CGEventCreateScrollWheelEvent2(src: Ref, units: u32, count: u32, a: i32, b: i32, c: i32) -> Ref;
    fn CGEventSetFlags(e: Ref, flags: u64);
    fn CGEventPost(tap: u32, e: Ref);
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, cb: TapFn, info: Ref) -> Ref;
    fn CGEventTapEnable(port: Ref, on: bool);
    fn CGAssociateMouseAndMouseCursorPosition(on: u32) -> i32;
    fn CGWarpMouseCursorPosition(p: Point) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGGetOnlineDisplayList(max: u32, out: *mut u32, n: *mut u32) -> i32;
    fn CGDisplayIsBuiltin(d: u32) -> u32;
    fn CGSetDisplayTransferByFormula(d: u32, r0: f32, r1: f32, rg: f32, g0: f32, g1: f32, gg: f32, b0: f32, b1: f32, bg: f32) -> i32;
    fn CGDisplayRestoreColorSyncSettings();
    fn CGGetDisplaysWithPoint(p: Point, max: u32, out: *mut u32, n: *mut u32) -> i32;
}

#[repr(C)] struct Address { selector: u32, scope: u32, element: u32 }

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectHasProperty(id: u32, a: *const Address) -> u8;
    fn AudioObjectGetPropertyData(id: u32, a: *const Address, qn: u32, q: *const c_void, size: *mut u32, out: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(id: u32, a: *const Address, qn: u32, q: *const c_void, size: u32, data: *const c_void) -> i32;
}

extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> Ref;
    fn dlsym(lib: Ref, name: *const c_char) -> Ref;
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, ctx: Ref, work: extern "C" fn(Ref));
}

/// Look up `$name` in a framework once, as a function of type `$ty`.
macro_rules! private {
    ($path:expr, $name:literal, $ty:ty) => {{
        static F: OnceLock<Option<usize>> = OnceLock::new();
        F.get_or_init(|| symbol($path, $name)).map(|p| unsafe { std::mem::transmute::<usize, $ty>(p) })
    }};
}

pub fn load(path: &str) -> Ref {
    let p = CString::new(path).unwrap();
    unsafe { dlopen(p.as_ptr(), 1) }
}
fn symbol(path: &str, name: &str) -> Option<usize> {
    let lib = load(path);
    if lib.is_null() { return None; }
    let n = CString::new(name).unwrap();
    let p = unsafe { dlsym(lib, n.as_ptr()) };
    (!p.is_null()).then_some(p as usize)
}

/// A CFString the caller releases.
fn cf(s: &str) -> Ref {
    let c = CString::new(s).unwrap();
    unsafe { CFStringCreateWithCString(std::ptr::null_mut(), c.as_ptr(), 0x0800_0100) }
}

pub fn now() -> f64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64()
}

// ---------------------------------------------------------------- trackpad

const MT: &str = "/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";

#[repr(C)] #[derive(Clone, Copy)]
struct Touch {
    frame: i32, time: f64, id: i32, state: i32, finger: i32, hand: i32,
    x: f32, y: f32, vx: f32, vy: f32, size: f32, _a: i32, angle: f32, major: f32, minor: f32,
    ax: f32, ay: f32, avx: f32, avy: f32, _b: i32, _c: i32, density: f32,
}
const _: () = assert!(std::mem::size_of::<Touch>() == 96);

type FrameFn = extern "C" fn(Ref, *const Touch, c_int, f64, c_int) -> c_int;

pub struct Frame { pub contacts: Vec<Contact>, pub time: f64, pub aspect: f32, pub mouse: bool }

struct Pad { dev: usize, aspect: f32, actuator: usize, mouse: bool }
static PADS: Mutex<Vec<Pad>> = Mutex::new(vec![]);
/// The trackpad touched last, so haptics land under the right finger.
static LAST: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static WANTED: AtomicBool = AtomicBool::new(false);
/// The panel is open and wants to see every touch.
pub static WATCH: AtomicBool = AtomicBool::new(false);
/// Magic Mouse support is switched on.
pub static MOUSE: AtomicBool = AtomicBool::new(false);
static SIDES: Mutex<Sides> = Mutex::new(Sides::new());
/// Frames seen since launch, for the health check.
pub static FRAMES: AtomicU32 = AtomicU32::new(0);
static SINK: OnceLock<fn(Frame)> = OnceLock::new();

extern "C" fn on_frame(dev: Ref, touches: *const Touch, n: c_int, _t: f64, _f: c_int) -> c_int {
    let all = if touches.is_null() || n <= 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(touches, n as usize) } };
    // 3 is a finger landing, 4 is a finger down. The rest hover or linger.
    let contacts: Vec<Contact> = all.iter().filter(|t| t.state == 3 || t.state == 4)
        .map(|t| Contact { id: t.id, x: t.x, y: t.y }).collect();
    let dev = dev as usize;
    FRAMES.fetch_add(1, Relaxed);
    let (aspect, mouse) = PADS.lock().ok().and_then(|p| p.iter().find(|p| p.dev == dev).map(|p| (p.aspect, p.mouse))).unwrap_or((1.6, false));
    if mouse {
        // The trackpad wins if both are in use.
        if !MOUSE.load(Relaxed) || ACTIVE.load(Relaxed) != 0 { return 0; }
        if let Some(contacts) = SIDES.lock().ok().and_then(|mut s| s.filter(&contacts)) { send(Frame { contacts, time: now(), aspect, mouse }); }
        return 0;
    }
    let active = ACTIVE.load(Relaxed);
    if active == 0 {
        if contacts.is_empty() { return 0; }
        ACTIVE.store(dev, Relaxed);
        LAST.store(dev, Relaxed);
        // Most touches start mid-pad. Those never leave this thread, so Rim costs nothing while you work.
        let c = contacts[0];
        WANTED.store(c.x < 0.2 || c.x > 0.8 || c.y < 0.2 || c.y > 0.8, Relaxed);
    } else if active != dev { return 0; }
    if contacts.is_empty() { ACTIVE.store(0, Relaxed); }
    if WANTED.load(Relaxed) || WATCH.load(Relaxed) {
        send(Frame { contacts, time: now(), aspect, mouse });
    }
    0
}

pub fn send(f: Frame) { unsafe { dispatch_async_f(&_dispatch_main_q, Box::into_raw(Box::new(f)) as Ref, deliver) }; }

/// Run something on the main thread and wait for its answer. None if the main thread is stuck.
pub fn ask_main<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    type Job = Box<dyn FnOnce() + Send>;
    extern "C" fn go(ctx: Ref) { let job = unsafe { Box::from_raw(ctx as *mut Job) }; job(); }
    let (tx, rx) = mpsc::channel();
    let job: Job = Box::new(move || { let _ = tx.send(f()); });
    unsafe { dispatch_async_f(&_dispatch_main_q, Box::into_raw(Box::new(job)) as Ref, go) };
    rx.recv_timeout(Duration::from_secs(3)).ok()
}

/// Send a signal to a process of ours. Signal 0 only asks whether it is there.
pub fn signal(pid: i32, what: c_int) -> bool {
    private!("/usr/lib/libSystem.B.dylib", "kill", extern "C" fn(c_int, c_int) -> c_int).is_some_and(|f| f(pid, what) == 0)
}

/// A real click of the mouse, for the self-test.
pub fn click(at: Point, right: bool) { press_for(at, right, 60) }
pub fn press_for(at: Point, right: bool, ms: u64) {
    let Some(make) = private!("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", "CGEventCreateMouseEvent", extern "C" fn(Ref, u32, Point, u32) -> Ref) else { return };
    for kind in if right { [5, 3, 4] } else { [5, 1, 2] } { // move, down, up
        let e = make(std::ptr::null_mut(), kind, at, right as u32);
        if !e.is_null() { unsafe { CGEventPost(0, e); CFRelease(e); } }
        std::thread::sleep(Duration::from_millis(if kind == 5 { 60 } else { ms }));
    }
}
/// The mouse button on its own, for a press that a finger on the trackpad is part of.
pub fn button(at: Point, down: bool) {
    let Some(make) = private!("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", "CGEventCreateMouseEvent", extern "C" fn(Ref, u32, Point, u32) -> Ref) else { return };
    let e = make(std::ptr::null_mut(), if down { 1 } else { 2 }, at, 0);
    if !e.is_null() { unsafe { CGEventPost(0, e); CFRelease(e); } }
}
pub fn escape() { key(53, 0); }

extern "C" fn deliver(ctx: Ref) {
    let frame = unsafe { Box::from_raw(ctx as *mut Frame) };
    if let Some(sink) = SINK.get() { sink(*frame); }
}

fn devices() -> Option<(Ref, Vec<Ref>)> {
    let list = private!(MT, "MTDeviceCreateList", extern "C" fn() -> Ref)?();
    if list.is_null() { return None; }
    let devs = unsafe { (0..CFArrayGetCount(list)).map(|i| CFArrayGetValueAtIndex(list, i)).collect() };
    Some((list, devs))
}

pub fn trackpad_count() -> usize {
    let Some((list, devs)) = devices() else { return 0 };
    unsafe { CFRelease(list) };
    devs.len()
}

/// Start listening to every trackpad, letting go of the ones from before. Returns how many devices exist.
pub fn start_trackpads(sink: fn(Frame)) -> usize {
    let _ = SINK.set(sink);
    let (Some(register), Some(unregister), Some(start), Some(stop)) = (
        private!(MT, "MTRegisterContactFrameCallback", extern "C" fn(Ref, FrameFn)),
        private!(MT, "MTUnregisterContactFrameCallback", extern "C" fn(Ref, FrameFn)),
        private!(MT, "MTDeviceStart", extern "C" fn(Ref, c_int) -> c_int),
        private!(MT, "MTDeviceStop", extern "C" fn(Ref) -> c_int),
    ) else { return 0 };

    let old: Vec<Pad> = std::mem::take(&mut *PADS.lock().unwrap());
    for p in &old { unregister(p.dev as Ref, on_frame); stop(p.dev as Ref); }
    // The old device list is never released: a frame may still be on its way from the framework's own
    // thread, and freeing the device under it crashes. That is a few bytes per wake from sleep.
    for p in &old { if p.actuator != 0 { unsafe { CFRelease(p.actuator as Ref) }; } }
    ACTIVE.store(0, Relaxed);

    let Some((_list, devs)) = devices() else { return 0 };
    let family = private!(MT, "MTDeviceGetFamilyID", extern "C" fn(Ref, *mut c_int) -> c_int);
    let dims = private!(MT, "MTDeviceGetSensorSurfaceDimensions", extern "C" fn(Ref, *mut c_int, *mut c_int) -> c_int);
    let mut found = vec![];
    for &d in &devs {
        let mut f = 0;
        if let Some(family) = family { family(d, &mut f); }
        let mouse = f == 112 || f == 113; // Magic Mouse, first and second kind
        let (mut w, mut h) = (0, 0);
        if let Some(dims) = dims { dims(d, &mut w, &mut h); }
        if !mouse && h > 0 && h < 3000 { continue; } // Touch Bar: under 30 mm tall
        found.push((d, if w > 0 && h > 0 { w as f32 / h as f32 } else if mouse { 0.57 } else { 1.6 }, mouse));
    }
    *PADS.lock().unwrap() = found.iter().map(|&(d, aspect, mouse)| Pad { dev: d as usize, aspect, actuator: if mouse { 0 } else { open_actuator(d) as usize }, mouse }).collect();
    for &(d, ..) in &found { register(d, on_frame); start(d, 0); }
    if let Some(&(d, ..)) = found.iter().find(|f| !f.2) { LAST.store(d as usize, Relaxed); }
    devs.len()
}

/// One line per device, for the health check.
pub fn describe_pads() -> Vec<String> {
    PADS.lock().map(|p| p.iter().map(|p| format!("{}, {:.2} wide per tall, haptics {}", if p.mouse { "Magic Mouse" } else { "trackpad" }, p.aspect, if p.actuator != 0 { "reachable" } else { "not reachable" })).collect()).unwrap_or_default()
}
/// Trackpads only: a mouse does not make Rim usable.
pub fn has_trackpad() -> bool { PADS.lock().is_ok_and(|p| p.iter().any(|p| !p.mouse)) }

fn open_actuator(dev: Ref) -> Ref {
    let none = std::ptr::null_mut();
    let (Some(id_of), Some(create), Some(open)) = (
        private!(MT, "MTDeviceGetDeviceID", extern "C" fn(Ref, *mut u64) -> c_int),
        private!(MT, "MTActuatorCreateFromDeviceID", extern "C" fn(u64) -> Ref),
        private!(MT, "MTActuatorOpen", extern "C" fn(Ref) -> c_int),
    ) else { return none };
    let mut id = 0u64;
    id_of(dev, &mut id);
    let a = create(id);
    if !a.is_null() && open(a) != 0 { unsafe { CFRelease(a) }; return none; }
    a
}

/// False when the trackpad in use has no actuator Rim can reach.
pub fn haptic(strength: u8) -> bool {
    let last = LAST.load(Relaxed);
    let a = PADS.lock().ok().and_then(|p| p.iter().find(|p| p.dev == last).map(|p| p.actuator)).unwrap_or(0);
    if a == 0 { return false; }
    let Some(fire) = private!(MT, "MTActuatorActuate", extern "C" fn(Ref, i32, u32, f32, f32) -> c_int) else { return false };
    let kind = match strength { 1 => 3, 2 => 4, _ => 6 };
    fire(a as Ref, kind, 0, 0.0, 2.0) == 0
}

pub fn mods() -> Mods {
    let f = unsafe { CGEventSourceFlagsState(0) };
    // Rim presses keys of its own, for undo and the like. Those are not typing.
    let (t, ago) = (now(), unsafe { CGEventSourceSecondsSinceLastEventType(1, 10) });
    let typing = ago < 0.35 && (t - ago - f64::from_bits(PRESSED.load(Relaxed))).abs() > 0.05;
    Mods { shift: f & SHIFT != 0, alt: f & ALT != 0, function: f & FN != 0, typing, pressed: unsafe { CGEventSourceButtonState(1, 0) } }
}

// ---------------------------------------------------------------- sound

const fn cc(s: &[u8; 4]) -> u32 { u32::from_be_bytes(*s) }

fn read<T: Copy + Default>(id: u32, a: &Address) -> Option<T> {
    let mut v = T::default();
    let mut n = std::mem::size_of::<T>() as u32;
    let ok = unsafe { AudioObjectHasProperty(id, a) != 0 && AudioObjectGetPropertyData(id, a, 0, std::ptr::null(), &mut n, &mut v as *mut T as *mut c_void) == 0 };
    ok.then_some(v)
}
fn write<T>(id: u32, a: &Address, v: T) -> bool {
    unsafe { AudioObjectHasProperty(id, a) != 0 && AudioObjectSetPropertyData(id, a, 0, std::ptr::null(), std::mem::size_of::<T>() as u32, &v as *const T as *const c_void) == 0 }
}
fn device(input: bool) -> Option<u32> {
    read(1, &Address { selector: if input { cc(b"dIn ") } else { cc(b"dOut") }, scope: cc(b"glob"), element: 0 }).filter(|d| *d != 0)
}
fn scope(input: bool) -> u32 { if input { cc(b"inpt") } else { cc(b"outp") } }
/// The balanced main volume first, then the raw master and channel volumes.
fn volumes(input: bool) -> [Address; 4] {
    let s = scope(input);
    [
        Address { selector: cc(b"vmvc"), scope: s, element: 0 },
        Address { selector: cc(b"volm"), scope: s, element: 0 },
        Address { selector: cc(b"volm"), scope: s, element: 1 },
        Address { selector: cc(b"volm"), scope: s, element: 2 },
    ]
}
fn get_volume(input: bool) -> Option<f32> {
    let d = device(input)?;
    if !input && muted(false) == Some(true) { return Some(0.0); }
    volumes(input).iter().find_map(|a| read::<f32>(d, a))
}
fn set_volume(input: bool, v: f32) {
    let Some(d) = device(input) else { return };
    let a = volumes(input);
    if !write(d, &a[0], v) && !write(d, &a[1], v) { write(d, &a[2], v); write(d, &a[3], v); }
    if v > 0.0 && muted(input) == Some(true) { set_muted(input, false); }
}
fn mute_at(input: bool) -> Address { Address { selector: cc(b"mute"), scope: scope(input), element: 0 } }
fn muted(input: bool) -> Option<bool> { read::<u32>(device(input)?, &mute_at(input)).map(|m| m != 0) }
fn set_muted(input: bool, on: bool) -> bool { device(input).is_some_and(|d| write(d, &mute_at(input), on as u32)) }

/// Mute or unmute. Devices with no mute switch drop to zero and come back. Returns whether it is muted now.
pub fn toggle_mute(input: bool) -> Option<bool> {
    settle();
    static SAVED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
    if let Some(m) = muted(input) { if set_muted(input, !m) { return Some(!m); } }
    let v = get_volume(input)?;
    let saved = &SAVED[input as usize];
    if v > 0.0 { saved.store((v as f64).to_bits(), Relaxed); set_volume(input, 0.0); Some(true) }
    else {
        let back = f64::from_bits(saved.load(Relaxed)) as f32;
        set_volume(input, if back > 0.0 { back } else { 0.5 });
        Some(false)
    }
}

/// Everything sound can play through, in the order macOS lists it.
fn outputs() -> Vec<u32> {
    let all = Address { selector: cc(b"dev#"), scope: cc(b"glob"), element: 0 };
    let (mut ids, mut n) = ([0u32; 64], 256u32);
    if unsafe { AudioObjectGetPropertyData(1, &all, 0, std::ptr::null(), &mut n, ids.as_mut_ptr() as *mut c_void) } != 0 { return vec![]; }
    let ok = Address { selector: cc(b"dflt"), scope: cc(b"outp"), element: 0 };
    ids[..(n / 4) as usize].iter().copied().filter(|d| read::<u32>(*d, &ok) == Some(1)).collect()
}
fn device_name(d: u32) -> Option<String> {
    let s = read::<usize>(d, &Address { selector: cc(b"lnam"), scope: cc(b"glob"), element: 0 })?;
    unsafe { objc2::rc::Retained::from_raw(s as *mut objc2_foundation::NSString) }.map(|s| s.to_string())
}
/// Switch sound to the next device along and return its name. None if there is only one.
pub fn next_output(dir: i32) -> Option<String> {
    settle();
    let all = outputs();
    if all.len() < 2 { return None; }
    let now = all.iter().position(|d| Some(*d) == device(false)).unwrap_or(0) as i32;
    let to = all[(now + dir).rem_euclid(all.len() as i32) as usize];
    write(1, &Address { selector: cc(b"dOut"), scope: cc(b"glob"), element: 0 }, to).then(|| device_name(to)).flatten()
}
/// For the health check: every output by name.
pub fn output_names() -> Vec<String> { outputs().into_iter().filter_map(device_name).collect() }
pub fn output_name() -> Option<String> { device_name(device(false)?) }
/// Bluetooth, or something in the headphone socket.
pub fn on_headphones() -> bool {
    let Some(d) = device(false) else { return false };
    let how = read::<u32>(d, &Address { selector: cc(b"tran"), scope: cc(b"glob"), element: 0 });
    let port = read::<u32>(d, &Address { selector: cc(b"ssrc"), scope: cc(b"outp"), element: 0 });
    how == Some(cc(b"blue")) || how == Some(cc(b"blea")) || port == Some(cc(b"hdpn"))
}

// ---------------------------------------------------------------- light

const DS: &str = "/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";

/// Which display a slide is changing: chosen when it starts, and kept until the next one.
static TARGET: AtomicU32 = AtomicU32::new(0);
const MONITOR: u32 = u32::MAX; // stands for "the external monitor, over DDC"

fn display_brightness(d: u32) -> Option<f32> {
    let f = private!(DS, "DisplayServicesGetBrightness", extern "C" fn(u32, *mut f32) -> c_int)?;
    let mut v = 0.0;
    (f(d, &mut v) == 0).then_some(v)
}

fn get_brightness() -> Option<f32> {
    let (mut under, mut n, mut ids, mut all) = (0u32, 0u32, [0u32; 16], 0u32);
    let builtin = unsafe {
        let e = CGEventCreate(std::ptr::null_mut());
        if !e.is_null() { CGGetDisplaysWithPoint(CGEventGetLocation(e), 1, &mut under, &mut n); CFRelease(e); }
        CGGetOnlineDisplayList(16, ids.as_mut_ptr(), &mut all);
        ids[..all.min(16) as usize].iter().copied().find(|d| CGDisplayIsBuiltin(*d) != 0)
    };
    // The screen with the pointer on it first, then the Mac's own.
    if n > 0 {
        if let Some(v) = display_brightness(under) { TARGET.store(under, Relaxed); return Some(v); }
        if Some(under) != builtin { if let Some(v) = monitor_brightness() { TARGET.store(MONITOR, Relaxed); return Some(v); } }
    }
    let d = builtin.unwrap_or_else(|| unsafe { CGMainDisplayID() });
    TARGET.store(d, Relaxed);
    display_brightness(d)
}
fn set_brightness(v: f32) {
    match TARGET.load(Relaxed) {
        MONITOR => set_monitor(v),
        d => if let Some(f) = private!(DS, "DisplayServicesSetBrightness", extern "C" fn(u32, f32) -> c_int) { f(d, v); },
    }
}

// Other makers' monitors speak DDC, slowly: each message needs a pause after it. So one thread owns the
// monitor, and only ever sends the newest value it was given.
enum Job { Look, Set(f32) }
/// The monitor's brightness, 0 to 1, as last read or set. None if there is not exactly one that answers.
static MONITOR_AT: Mutex<Option<f32>> = Mutex::new(None);

fn monitor_thread() -> &'static mpsc::Sender<Job> {
    static TX: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut found: Option<(Ref, u16)> = None;
            while let Ok(mut job) = rx.recv() {
                while matches!(job, Job::Set(_)) { match rx.try_recv() { Ok(next) => job = next, Err(_) => break } }
                match job {
                    Job::Look => {
                        if let Some((s, _)) = found.take() { unsafe { CFRelease(s) }; }
                        let seen = find_monitor().and_then(|s| match read_monitor(s) {
                            Some((now, max)) => Some((s, now, max)),
                            None => { unsafe { CFRelease(s) }; None }
                        });
                        *MONITOR_AT.lock().unwrap() = seen.map(|(_, now, max)| now as f32 / max as f32);
                        found = seen.map(|(s, _, max)| (s, max));
                    }
                    Job::Set(v) => if let Some((s, max)) = found { write_monitor(s, &ddc::set((v * max as f32).round() as u16)); },
                }
            }
        });
        tx
    })
}
/// Look for the monitor again, after displays come or go.
pub fn look_for_monitor() { let _ = monitor_thread().send(Job::Look); }
pub fn monitor_brightness() -> Option<f32> { MONITOR_AT.lock().ok().and_then(|m| *m) }
fn set_monitor(v: f32) {
    if let Ok(mut m) = MONITOR_AT.lock() { if m.is_some() { *m = Some(v); } }
    let _ = monitor_thread().send(Job::Set(v));
}
pub fn display_count() -> u32 {
    let (mut ids, mut n) = ([0u32; 16], 0);
    unsafe { CGGetOnlineDisplayList(16, ids.as_mut_ptr(), &mut n) };
    n
}

const IOKIT: &str = "/System/Library/Frameworks/IOKit.framework/IOKit";

/// Apple silicon only. With two monitors there is no safe way to tell which is which, so Rim leaves both alone.
fn find_monitor() -> Option<Ref> {
    let matching = private!(IOKIT, "IOServiceMatching", extern "C" fn(*const c_char) -> Ref)?;
    let services = private!(IOKIT, "IOServiceGetMatchingServices", extern "C" fn(u32, Ref, *mut u32) -> c_int)?;
    let next = private!(IOKIT, "IOIteratorNext", extern "C" fn(u32) -> u32)?;
    let release = private!(IOKIT, "IOObjectRelease", extern "C" fn(u32) -> c_int)?;
    let property = private!(IOKIT, "IORegistryEntryCreateCFProperty", extern "C" fn(u32, Ref, Ref, u32) -> Ref)?;
    let open = private!(IOKIT, "IOAVServiceCreateWithService", extern "C" fn(Ref, u32) -> Ref)?;
    let null = std::ptr::null_mut();
    let (location, external) = (cf("Location"), cf("External"));
    let mut found = vec![];
    let mut iter = 0;
    if services(0, matching(c"DCPAVServiceProxy".as_ptr()), &mut iter) == 0 {
        loop {
            let e = next(iter);
            if e == 0 { break; }
            let at = property(e, location, null, 0);
            if !at.is_null() {
                if unsafe { CFEqual(at, external) } != 0 { let s = open(null, e); if !s.is_null() { found.push(s); } }
                unsafe { CFRelease(at) };
            }
            release(e);
        }
        release(iter);
    }
    unsafe { CFRelease(location); CFRelease(external); }
    if found.len() == 1 { return found.pop(); }
    for s in found { unsafe { CFRelease(s) }; }
    None
}
fn write_monitor(s: Ref, msg: &[u8]) -> bool {
    let Some(f) = private!(IOKIT, "IOAVServiceWriteI2C", extern "C" fn(Ref, u32, u32, *const u8, u32) -> c_int) else { return false };
    let mut ok = false;
    for _ in 0..2 { // monitors drop messages now and then
        ok |= f(s, ddc::CHIP, ddc::ADDRESS, msg.as_ptr(), msg.len() as u32) == 0;
        std::thread::sleep(Duration::from_millis(12));
    }
    ok
}
fn read_monitor(s: Ref) -> Option<(u16, u16)> {
    let f = private!(IOKIT, "IOAVServiceReadI2C", extern "C" fn(Ref, u32, u32, *mut u8, u32) -> c_int)?;
    (0..4).find_map(|_| {
        if !write_monitor(s, &ddc::ask()) { return None; }
        std::thread::sleep(Duration::from_millis(50));
        let mut r = [0u8; 11];
        if f(s, ddc::CHIP, ddc::ADDRESS, r.as_mut_ptr(), 11) != 0 { return None; }
        ddc::reply(&r)
    })
}

// Changing a level can take the sound or display system a few milliseconds. Fingers move faster than that,
// so one thread makes the changes, always with the newest value, and drawing never waits for it.
/// Tell macOS this thread moves something a person is watching, so its short sleeps stay short.
pub fn prompt() {
    if let Some(f) = private!("/usr/lib/libSystem.B.dylib", "pthread_set_qos_class_self_np", extern "C" fn(u32, c_int) -> c_int) { f(0x21, 0); }
}

static WANT: Mutex<[Option<f32>; 4]> = Mutex::new([None; 4]);
static WAKE: Condvar = Condvar::new();
const SLOW: [Control; 4] = [Control::Volume, Control::Mic, Control::Brightness, Control::Warmth];

fn change(c: Control, v: f32) {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| { std::thread::spawn(|| { prompt(); loop {
        let (i, v) = {
            let mut w = WANT.lock().unwrap();
            loop {
                if let Some(i) = w.iter().position(|x| x.is_some()) { break (i, w[i].unwrap()); }
                w = WAKE.wait(w).unwrap();
            }
        };
        objc2::rc::autoreleasepool(|_| match SLOW[i] {
            Control::Volume => set_volume(false, v),
            Control::Mic => set_volume(true, v),
            Control::Brightness => set_brightness(v),
            _ => { crate::mac::warmth(Some(v)); }
        });
        // Only done if nothing newer came in meanwhile.
        let mut w = WANT.lock().unwrap();
        if w[i] == Some(v) { w[i] = None; }
    } }); });
    if let Some(i) = SLOW.iter().position(|s| *s == c) { WANT.lock().unwrap()[i] = Some(v); WAKE.notify_one(); }
}
/// Wait until every change asked for has been made.
pub fn settle() {
    for _ in 0..200 { if WANT.lock().unwrap().iter().all(|w| w.is_none()) { return; } std::thread::sleep(Duration::from_millis(1)); }
}

// Extra dim turns the picture itself down, so it works on any screen. macOS undoes it when Rim quits.
static DIM: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0
fn dim(v: f32) {
    DIM.store(v.to_bits(), Relaxed);
    let top = 0.2 + 0.8 * v; // never so dark that you cannot find your way back
    let (mut ids, mut n) = ([0u32; 16], 0);
    unsafe {
        CGGetOnlineDisplayList(16, ids.as_mut_ptr(), &mut n);
        for d in &ids[..n.min(16) as usize] { CGSetDisplayTransferByFormula(*d, 0.0, top, 1.0, 0.0, top, 1.0, 0.0, top, 1.0); }
    }
}
fn dimmed() -> f32 { f32::from_bits(DIM.load(Relaxed)) }
/// macOS forgets the dimming when screens sleep or change.
pub fn dim_again() { if dimmed() < 1.0 { dim(dimmed()); } }
/// How bright the picture on the main screen really is, 0.2 to 1.
pub fn picture_top() -> Option<f32> {
    let f = private!("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", "CGGetDisplayTransferByFormula", extern "C" fn(u32, *mut f32, *mut f32, *mut f32, *mut f32, *mut f32, *mut f32, *mut f32, *mut f32, *mut f32) -> i32)?;
    let mut v = [0f32; 9];
    let p = v.as_mut_ptr();
    let at = |i: usize| unsafe { p.add(i) };
    (f(unsafe { CGMainDisplayID() }, p, at(1), at(2), at(3), at(4), at(5), at(6), at(7), at(8)) == 0).then_some(v[1])
}
/// Whether the screen takes it, leaving it as it was.
pub fn can_dim() -> bool {
    let ok = unsafe { CGSetDisplayTransferByFormula(CGMainDisplayID(), 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0) == 0 };
    unsafe { CGDisplayRestoreColorSyncSettings() };
    dim_again();
    ok
}
pub fn undim() { if dimmed() < 1.0 { DIM.store(1f32.to_bits(), Relaxed); unsafe { CGDisplayRestoreColorSyncSettings() }; } }

pub fn get_level(c: Control) -> Option<f32> {
    if let Some(i) = SLOW.iter().position(|s| *s == c) { if let Some(v) = WANT.lock().unwrap()[i] { return Some(v); } }
    match c {
        Control::Warmth => crate::mac::warmth(None),
        Control::Dim => Some(dimmed()),
        Control::Volume => get_volume(false),
        Control::Mic => get_volume(true),
        Control::Brightness => get_brightness(),
        Control::Keylight => crate::mac::keylight(None),
        _ => None,
    }
}
pub fn set_level(c: Control, v: f32) {
    match c {
        Control::Keylight => { crate::mac::keylight(Some(v)); }
        Control::Dim => if v < 1.0 { dim(v) } else { undim() },
        _ => change(c, v),
    }
}

/// Flip the system appearance. Returns whether it is dark now.
pub fn is_dark() -> Option<bool> {
    private!("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", "SLSGetAppearanceThemeLegacy", extern "C" fn() -> bool).map(|get| get())
}
pub fn toggle_dark() -> Option<bool> {
    const SL: &str = "/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
    let get = private!(SL, "SLSGetAppearanceThemeLegacy", extern "C" fn() -> bool)?;
    let set = private!(SL, "SLSSetAppearanceThemeLegacy", extern "C" fn(bool))?;
    let dark = !get();
    set(dark);
    Some(dark)
}
pub fn lock_screen() -> bool {
    match private!("/System/Library/PrivateFrameworks/login.framework/login", "SACLockScreenImmediate", extern "C" fn() -> c_int) {
        Some(f) => { f(); true }
        None => false,
    }
}

// ---------------------------------------------------------------- keys, scrolling, pointer

const SHIFT: u64 = 0x2_0000;
const CTRL: u64 = 0x4_0000;
const ALT: u64 = 0x8_0000;
const CMD: u64 = 0x10_0000;
const FN: u64 = 0x80_0000;
const PAD: u64 = 0x20_0000;

/// When Rim itself last pressed a key.
static PRESSED: AtomicU64 = AtomicU64::new(0);
fn press(code: u16, flags: u64, down: bool) {
    if down {
        let last = f64::from_bits(PRESSED.swap(now().to_bits(), Relaxed));
        if now() - last > 0.15 { WAS.store(believed(), Relaxed); }
    }
    unsafe {
        let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
        if e.is_null() { return; }
        CGEventSetFlags(e, flags);
        CGEventPost(0, e);
        CFRelease(e);
    }
}
/// macOS takes the modifiers of the last key event for the ones held now, until told otherwise. So after a shortcut
/// the ones from before it are put back, or the next click would count as a ⌘-click.
fn key(code: u16, flags: u64) {
    press(code, flags, true);
    if SWITCHING.load(Relaxed) { return press(code, CMD, false); } // that ⌘ is meant to stay down
    let was = WAS.load(Relaxed);
    press(code, was, false);
    if let Some((_, m)) = [(CMD, 55), (CTRL, 59), (SHIFT, 56)].into_iter().find(|(f, _)| flags & f != 0 && was & f == 0) { press(m, was, false); }
}
/// The modifiers held before Rim's latest burst of keys. Looking in the middle of one would find Rim's own.
static WAS: AtomicU64 = AtomicU64::new(0);
/// The modifiers macOS believes are held.
pub fn believed() -> u64 { (unsafe { CGEventSourceFlagsState(0) }) & (SHIFT | CTRL | ALT | CMD | FN) }

/// The key that types `ch` on the keyboard layout in use, so undo is undo on AZERTY and Dvorak too.
/// Main thread only, which is a rule of the input source functions.
pub fn key_for(ch: char) -> Option<u16> {
    const C: &str = "/System/Library/Frameworks/Carbon.framework/Carbon";
    type Translate = extern "C" fn(*const u8, u16, u16, u32, u32, u32, *mut u32, usize, *mut usize, *mut u16) -> i32;
    let source = private!(C, "TISCopyCurrentKeyboardLayoutInputSource", extern "C" fn() -> Ref)?;
    let property = private!(C, "TISGetInputSourceProperty", extern "C" fn(Ref, Ref) -> Ref)?;
    let kind = private!(C, "LMGetKbdType", extern "C" fn() -> u8)?;
    let translate = private!(C, "UCKeyTranslate", Translate)?;
    let name = symbol(C, "kTISPropertyUnicodeKeyLayoutData")? as *const Ref;
    let src = source();
    if src.is_null() { return None; }
    let data = property(src, unsafe { *name });
    let found = (!data.is_null()).then(|| unsafe { CFDataGetBytePtr(data) }).and_then(|layout| (0..64u16).find(|code| {
        let (mut dead, mut n, mut out) = (0u32, 0usize, [0u16; 4]);
        translate(layout, *code, 3, 0, kind() as u32, 1, &mut dead, 4, &mut n, out.as_mut_ptr()) == 0 && n == 1 && out[0] as u32 == ch as u32
    }));
    unsafe { CFRelease(src) };
    found
}

static SWITCHING: AtomicBool = AtomicBool::new(false);

pub fn step(c: Control, dir: i32) {
    let up = dir > 0;
    match c {
        Control::Tabs => key(48, CTRL | if up { 0 } else { SHIFT }),
        Control::Undo => key(key_for('z').unwrap_or(6), CMD | if up { SHIFT } else { 0 }),
        Control::Zoom if up => key(key_for('+').or_else(|| key_for('=')).unwrap_or(24), CMD),
        Control::Zoom => key(key_for('-').unwrap_or(27), CMD),
        Control::Spaces => key(if up { 124 } else { 123 }, CTRL | FN | PAD),
        Control::Windows => key(key_for('`').unwrap_or(50), CMD | if up { 0 } else { SHIFT }),
        Control::Seek => key(if up { 124 } else { 123 }, FN | PAD),
        Control::History => key(key_for(if up { ']' } else { '[' }).unwrap_or(if up { 30 } else { 33 }), CMD),
        Control::Apps => {
            // Hold ⌘ down until the finger lifts, so macOS shows its own app switcher.
            if !SWITCHING.swap(true, Relaxed) { press(55, CMD, true); }
            key(48, CMD | if up { 0 } else { SHIFT });
        }
        _ => {}
    }
}
/// ⌘C or ⌘V. With `to`, straight to that app, for when Rim's own panel has the keyboard.
pub fn edit(paste: bool, to: Option<i32>) {
    let code = if paste { key_for('v').unwrap_or(9) } else { key_for('c').unwrap_or(8) };
    let direct = private!("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", "CGEventPostToPid", extern "C" fn(i32, Ref));
    let (Some(pid), Some(post)) = (to, direct) else { return key(code, CMD) };
    for down in [true, false] {
        unsafe {
            let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
            if e.is_null() { return; }
            CGEventSetFlags(e, if down { CMD } else { 0 });
            post(pid, e);
            CFRelease(e);
        }
    }
}
/// For the self-test: ⌘A, and a key that is not Rim's. F13 does nothing.
pub fn select_all() { key(0, CMD) }
/// ⌘A the way Rim used to press it, to see what that leaves behind.
pub fn careless_select_all() { press(0, CMD, true); press(0, CMD, false) }
pub fn just_key_up() { press(0, 0, false) }
pub fn command_up() { press(55, 0, false) }
pub fn stray_key() { key(105, 0); PRESSED.store(f64::MIN.to_bits(), Relaxed); }
/// The emoji picker: ⌃⌘Space.
pub fn emoji() { key(49, CTRL | CMD) }
/// Let go of anything [`step`] is still holding.
pub fn release_keys() { if SWITCHING.swap(false, Relaxed) { press(55, 0, false); } }

pub fn scroll(px: i32) {
    unsafe {
        let e = CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 1, px, 0, 0);
        if e.is_null() { return; }
        CGEventSetFlags(e, 0);
        CGEventPost(0, e);
        CFRelease(e);
    }
}
pub fn post(event: Ref) { unsafe { CGEventPost(0, event) } }

static TAP: AtomicUsize = AtomicUsize::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
static HELD_AT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static DROP_UNTIL: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicBool = AtomicBool::new(false);

fn held_at() -> Point { Point { x: f64::from_bits(HELD_AT[0].load(Relaxed)), y: f64::from_bits(HELD_AT[1].load(Relaxed)) } }

extern "C" fn on_input(_: Ref, kind: u32, event: Ref, _: Ref) -> Ref {
    let drop = std::ptr::null_mut();
    match kind {
        // macOS switched the tap off for being slow, or on user input
        0xFFFF_FFFE | 0xFFFF_FFFF => { filter(true); event }
        5 | 6 | 22 if HELD.load(Relaxed) => { unsafe { CGWarpMouseCursorPosition(held_at()) }; drop }
        1 if now() < f64::from_bits(DROP_UNTIL.load(Relaxed)) => { DROPPED.store(true, Relaxed); drop }
        2 if DROPPED.swap(false, Relaxed) => drop,
        _ => event,
    }
}

/// Needs Accessibility access. Returns true once the filter exists.
pub fn install_filter() -> bool {
    if TAP.load(Relaxed) != 0 { return true; }
    let mask = 1 << 1 | 1 << 2 | 1 << 5 | 1 << 6 | 1 << 22;
    unsafe {
        let port = CGEventTapCreate(0, 0, 0, mask, on_input, std::ptr::null_mut());
        if port.is_null() { return false; }
        let src = CFMachPortCreateRunLoopSource(std::ptr::null_mut(), port, 0);
        CFRunLoopAddSource(CFRunLoopGetMain(), src, kCFRunLoopCommonModes);
        CGEventTapEnable(port, false);
        TAP.store(port as usize, Relaxed);
    }
    true
}
/// The filter is only switched on around gestures, so it never sits between you and your mouse.
pub fn filter(on: bool) {
    let port = TAP.load(Relaxed);
    if port != 0 { unsafe { CGEventTapEnable(port as Ref, on) }; }
}
pub fn drop_clicks_until(t: f64) { DROP_UNTIL.store(t.to_bits(), Relaxed); }

pub fn hold_pointer(on: bool) {
    if HELD.load(Relaxed) == on { return; }
    unsafe {
        if on {
            let e = CGEventCreate(std::ptr::null_mut());
            if e.is_null() { return; }
            let p = CGEventGetLocation(e);
            CFRelease(e);
            HELD_AT[0].store(p.x.to_bits(), Relaxed);
            HELD_AT[1].store(p.y.to_bits(), Relaxed);
            CGAssociateMouseAndMouseCursorPosition(0);
        } else {
            CGWarpMouseCursorPosition(held_at());
            CGAssociateMouseAndMouseCursorPosition(1);
        }
    }
    HELD.store(on, Relaxed);
}
pub fn pointer_held() -> bool { HELD.load(Relaxed) }

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementSetMessagingTimeout(el: Ref, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(el: Ref, name: Ref, out: *mut Ref) -> i32;
    fn AXUIElementSetAttributeValue(el: Ref, name: Ref, value: Ref) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Ref;
    fn AXValueGetValue(v: Ref, kind: u32, out: *mut c_void) -> u8;
}
pub fn trusted() -> bool { unsafe { AXIsProcessTrusted() != 0 } }
/// Ask macOS to show its Accessibility prompt, which also lists Rim in System Settings.
pub fn ask_trust(options: Ref) { unsafe { AXIsProcessTrustedWithOptions(options) }; }

pub fn filter_ready() -> bool { TAP.load(Relaxed) != 0 }
/// Whether the private pieces behind dark mode and the lock action exist, without using them.
pub fn has(what: &str) -> bool {
    match what {
        "dark" => symbol("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", "SLSSetAppearanceThemeLegacy").is_some(),
        _ => symbol("/System/Library/PrivateFrameworks/login.framework/login", "SACLockScreenImmediate").is_some(),
    }
}

// ---------------------------------------------------------------- windows

#[repr(C)] #[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

/// The window a slide is moving. Coordinates run down from the top left of the main screen.
pub struct Window(Ref);
// Accessibility calls are messages to the other app, and may come from any thread.
unsafe impl Send for Window {}
unsafe impl Sync for Window {}
impl Drop for Window { fn drop(&mut self) { unsafe { CFRelease(self.0) } } }

const POINT: u32 = 1;
const SIZE: u32 = 2;

fn attribute(el: Ref, name: &str) -> Option<Ref> {
    let n = cf(name);
    let mut out = std::ptr::null_mut();
    let e = unsafe { AXUIElementCopyAttributeValue(el, n, &mut out) };
    unsafe { CFRelease(n) };
    (e == 0 && !out.is_null()).then_some(out)
}

impl Window {
    pub fn front(pid: i32) -> Option<Window> {
        unsafe {
            let app = AXUIElementCreateApplication(pid);
            if app.is_null() { return None; }
            AXUIElementSetMessagingTimeout(app, 0.25); // a stuck app must not freeze Rim
            let w = attribute(app, "AXFocusedWindow").or_else(|| attribute(app, "AXMainWindow"));
            CFRelease(app);
            let w = w?;
            AXUIElementSetMessagingTimeout(w, 0.25);
            Some(Window(w))
        }
    }
    fn pair(&self, name: &str, kind: u32) -> Option<Point> {
        let v = attribute(self.0, name)?;
        let mut p = Point { x: 0.0, y: 0.0 };
        let ok = unsafe { AXValueGetValue(v, kind, &mut p as *mut Point as *mut c_void) } != 0;
        unsafe { CFRelease(v) };
        ok.then_some(p)
    }
    pub fn frame(&self) -> Option<Rect> {
        let (p, s) = (self.pair("AXPosition", POINT)?, self.pair("AXSize", SIZE)?);
        Some(Rect { x: p.x, y: p.y, w: s.x, h: s.y })
    }
    fn put(&self, name: &str, kind: u32, p: Point) -> bool {
        unsafe {
            let (n, v) = (cf(name), AXValueCreate(kind, &p as *const Point as *const c_void));
            let e = if v.is_null() { -1 } else { AXUIElementSetAttributeValue(self.0, n, v) };
            CFRelease(n);
            if !v.is_null() { CFRelease(v); }
            e == 0
        }
    }
    /// Size, place, size again: macOS shrinks a window that would hang off the screen from where it is now.
    pub fn set_frame(&self, r: Rect) -> bool {
        let (at, size) = (Point { x: r.x, y: r.y }, Point { x: r.w, y: r.h });
        self.put("AXSize", SIZE, size);
        let moved = self.put("AXPosition", POINT, at);
        self.put("AXSize", SIZE, size);
        moved
    }
}

static GOAL: Mutex<Option<(Arc<Window>, Rect)>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
/// How the last glide went: its steps, and the slowest of them in milliseconds.
pub static GLIDE: Mutex<(u32, u128)> = Mutex::new((0, 0));
/// How long an app may take over one step before the rest is skipped.
pub const TOO_SLOW: u128 = 45;
/// Finish any glide now, so a window is never measured halfway.
pub fn land() {
    let Some((w, to)) = GOAL.lock().unwrap().take() else { return };
    for _ in 0..60 { if !BUSY.load(Relaxed) { break; } std::thread::sleep(Duration::from_millis(1)); }
    w.set_frame(to);
}

/// Glide a window to a new frame on a thread of its own, so a slow app cannot make Rim stutter.
/// A newer call takes over from wherever the window has got to. Returns false if the window will not move.
pub fn carry(w: &Arc<Window>, to: Rect, glide: bool) -> bool {
    let Some(mut at) = w.frame() else { return false };
    if !glide { *GOAL.lock().unwrap() = None; return w.set_frame(to); }
    // The first step is made here, to learn whether the window can be moved at all.
    let part = |a: Rect, b: Rect, k: f64| Rect { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k, w: a.w + (b.w - a.w) * k, h: a.h + (b.h - a.h) * k };
    at = part(at, to, 0.15);
    if !w.set_frame(at) { return false; }
    let mut goal = GOAL.lock().unwrap();
    *goal = Some((w.clone(), to));
    if BUSY.swap(true, Relaxed) { return true; }
    drop(goal);
    *GLIDE.lock().unwrap() = (1, 0);
    std::thread::spawn(move || {
        prompt();
        let mut last = Instant::now();
        let mut took = Duration::ZERO;
        loop {
            std::thread::sleep(Duration::from_millis(14).saturating_sub(last.elapsed()));
            let dt = last.elapsed().as_secs_f64();
            last = Instant::now();
            let mut goal = GOAL.lock().unwrap();
            let Some((w, to)) = goal.clone() else { BUSY.store(false, Relaxed); return };
            at = part(at, to, 1.0 - (-dt * 20.0).exp());
            let far = [at.x - to.x, at.y - to.y, at.w - to.w, at.h - to.h].iter().fold(0.0f64, |m, d| m.max(d.abs()));
            // Some apps take a while to redraw at each size. For those, arriving beats gliding.
            let done = far < 1.5 || took.as_millis() > TOO_SLOW;
            if done { *goal = None; BUSY.store(false, Relaxed); }
            drop(goal);
            let start = Instant::now();
            w.set_frame(if done { to } else { at });
            took = start.elapsed();
            { let mut g = GLIDE.lock().unwrap(); *g = (g.0 + 1, if done { g.1 } else { g.1.max(took.as_millis()) }); }
            if done { return; }
        }
    });
    true
}

/// End the process on the spot. Everything worth saving must be saved by now.
pub fn leave_now(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    if let Some(f) = private!("/usr/lib/libSystem.B.dylib", "_exit", extern "C" fn(c_int)) { f(code); }
    std::process::abort()
}
