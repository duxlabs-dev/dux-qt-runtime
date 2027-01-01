//! A process that draws for another one and was given no GPU.
#![cfg(all(target_os = "linux", not(feature = "null-gpu")))]

/// The drivers of GPUs cost it memory for nothing, and are code that its sandbox is there to do without.
#[test]
fn draws_on_the_processor_and_loads_no_other_driver() {
    dux_rune::stay_small(None);
    let info = dux_rune::Offscreen::default().info();
    if !info.contains("llvmpipe") && !std::path::Path::new("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json").exists() {
        return eprintln!("skipped without lavapipe: {info}");
    }
    assert!(info.contains("llvmpipe"), "{info}");
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let drivers: std::collections::BTreeSet<_> =
        maps.lines().filter_map(|l| l.rsplit('/').next()).filter(|name| name.starts_with("libvulkan_")).collect();
    assert_eq!(drivers.len(), 1, "{drivers:?}");
}

/// Nor does it take another GPU than the one it was given: it is that one that its sandbox lets it have.
#[test]
fn takes_no_other_gpu_than_it_was_given() {
    const ALONE: &str = "DUX_TEST_NO_SUCH_GPU";
    if std::env::var_os(ALONE).is_some() {
        // A render node that isn't there.
        dux_rune::stay_small(Some(rustix::fs::makedev(226, 255)));
        let why = dux_rune::Offscreen::default().card().expect_err("it draws with another");
        assert!(why.contains("226:255"), "{why}");
        return;
    }
    // A process decides this once.
    let mut alone = std::process::Command::new(std::env::current_exe().unwrap());
    alone.args(["--exact", "takes_no_other_gpu_than_it_was_given"]).env(ALONE, "1");
    let out = alone.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}
