/// Answers cargo-nextest, which asks a test program for its tests. True when that was all it wanted.
pub fn listed(test: &str) -> bool {
    let asked = |argument: &str| std::env::args().any(|a| a == argument);
    if asked("--list") && !asked("--ignored") {
        println!("{test}: test");
    }
    asked("--list")
}
