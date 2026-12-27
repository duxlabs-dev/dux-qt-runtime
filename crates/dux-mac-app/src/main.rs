//! What `cargo xtask bundle` puts into an app as the program it starts with. docs/MACOS_APP.md says how it all fits.

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod bus;
#[cfg(target_os = "macos")]
mod daemon;
#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
mod ffi;
#[cfg(target_os = "macos")]
mod host;
#[cfg(target_os = "macos")]
mod login;
#[cfg(target_os = "macos")]
mod openers;
#[cfg(target_os = "macos")]
mod places;
#[cfg(target_os = "macos")]
mod volumes;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    host::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("This is for macOS app bundles.");
}
