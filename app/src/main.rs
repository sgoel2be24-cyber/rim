#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod sys;

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args().any(|a| a == "--check") { mac::check_only() } else { mac::run() }
    #[cfg(not(target_os = "macos"))]
    eprintln!("Rim runs on macOS. Everywhere else, open the demo.");
}
