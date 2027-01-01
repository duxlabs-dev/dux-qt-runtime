//! What a process can do once it has confined itself, without bubblewrap around it. Each case is a process of its own,
//! since there is no way back.

#[cfg(target_os = "linux")]
#[path = "confine/linux.rs"]
mod linux;

fn main() {
    #[cfg(target_os = "linux")]
    std::process::exit(linux::main());
}
