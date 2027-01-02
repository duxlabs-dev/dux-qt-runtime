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

/// A system with programs of two architectures has the driver twice, and only one of them can be loaded.
#[test]
fn draws_with_the_driver_that_was_chosen_for_it() {
    const ALONE: &str = "DUX_TEST_CHOSEN_DRIVER";
    if std::env::var_os(ALONE).is_some() {
        dux_rune::stay_small(None);
        let info = dux_rune::Offscreen::default().card().unwrap_or_else(|why| panic!("{why}"));
        assert!(info.contains("llvmpipe"), "{info}");
        return;
    }
    let chosen = std::path::Path::new("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json");
    if !chosen.exists() {
        return eprintln!("skipped without lavapipe");
    }
    let config = std::env::temp_dir().join(format!("dux-rune-drivers-{}", std::process::id()));
    let dir = config.join("vulkan/icd.d");
    std::fs::create_dir_all(&dir).unwrap();
    let other =
        r#"{"file_format_version":"1.0.1","ICD":{"library_path":"/nowhere/libvulkan_lvp.so","api_version":"1.4"}}"#;
    let mut ended = Vec::new();
    for (name, named) in [("lvp_icd.json", Some(chosen)), ("lvp_icd.other.json", None)] {
        std::fs::write(dir.join(name), other).unwrap();
        let mut alone = std::process::Command::new(std::env::current_exe().unwrap());
        alone.args(["--exact", "draws_with_the_driver_that_was_chosen_for_it"]).env(ALONE, "1");
        // It is looked through before the system's own.
        alone.env("XDG_CONFIG_HOME", &config).env_remove("VK_DRIVER_FILES").env_remove("VK_ICD_FILENAMES");
        alone.envs(named.map(|file| ("VK_DRIVER_FILES", file)));
        ended.push((name, alone.output().unwrap()));
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_dir_all(&config).unwrap();
    for (name, out) in ended {
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stdout));
    }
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
