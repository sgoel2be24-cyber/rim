#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod play;
#[cfg(target_os = "macos")]
mod sys;

fn main() {
    #[cfg(target_os = "macos")]
    {
        let asked = |flag: &str| std::env::args().any(|a| a == flag);
        if asked("--check") { mac::check_only() } else { mac::run(asked("--play")) }
    }
    #[cfg(not(target_os = "macos"))]
    eprintln!("Rim runs on macOS. Everywhere else, open the demo.");
}
