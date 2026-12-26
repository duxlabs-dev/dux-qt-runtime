//! `--check` tells people without a Vulkan driver what to install.
#![cfg(target_os = "linux")]

use std::process::Command;

#[test]
fn a_missing_driver_is_named() {
    let mut check = Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime"));
    let output = check.arg("--check").env("VK_DRIVER_FILES", "/dev/null").env("VK_ICD_FILENAMES", "/dev/null").output();
    let output = output.unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(said.contains("libvulkan.so.1") && said.contains("vulkan-radeon"), "{said}");
}

#[test]
fn drawing_on_the_processor_is_said() {
    let Some(driver) = ["/usr/share/vulkan/icd.d/lvp_icd.x86_64.json", "/usr/share/vulkan/icd.d/lvp_icd.json"]
        .into_iter()
        .find(|path| std::path::Path::new(path).exists())
    else {
        eprintln!("Skipping the processor check (no lavapipe)");
        return;
    };
    let mut check = Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime"));
    let output = check.arg("--check").env("VK_DRIVER_FILES", driver).env("VK_ICD_FILENAMES", driver).output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && said.contains("That is the processor"), "{said}");
}
