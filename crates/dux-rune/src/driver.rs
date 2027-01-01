//! Which GPU to draw with on Linux, and through which driver.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use rune_gpu as gpu;
use rune_gpu::pick::vulkan_icd::discovery::{ParsedManifest, icd_search_dirs, parse_manifest_json};
use rune_gpu::pick::{compositor_device_from_dev_t, compositor_instance, compositor_instance_for_device, pick};
use rune_gpu::vulkan::with_direct_drivers;

const INSTALL: &str = "Install Vulkan's loader (libvulkan.so.1) and the Vulkan driver of your graphics card, such as \
    vulkan-radeon, vulkan-intel, mesa-vulkan-drivers or nvidia-utils";

/// The compositor's GPU through its driver alone, as others that are installed take time and memory and wake a laptop's
/// second card. Where that can't be, or the user chose something else, all drivers are there to pick from.
pub fn open() -> Result<(gpu::Instance, gpu::Adapter), String> {
    // Vulkan's loader can crash in one thread that asks for the extensions while another makes an instance.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let any = gpu::InstanceDescriptor::new_without_display_handle;
    // In a debug build Rune asks for Vulkan's checks, and all drivers with them. `VK_INSTANCE_LAYERS` still has both.
    let plain = gpu::InstanceDescriptor { flags: gpu::InstanceFlags::empty(), ..any() };
    let found = match crate::small::gpu() {
        None => compositor_instance(plain).map(|(instance, found)| (instance, found.adapter)),
        Some(Some(node)) => compositor_device_from_dev_t(node)
            .and_then(|device| compositor_instance_for_device(plain, &device))
            .map(|(instance, found)| (instance, found.adapter)),
        Some(None) => on_the_processor(plain),
    };
    if let Some(found) = found {
        return Ok(found);
    }
    let instance = gpu::Instance::new(any());
    let adapter = pick(&instance, None, true).map_err(helpful)?.adapter;
    Ok((instance, adapter))
}

/// Mesa's driver that needs no GPU, and no other.
fn on_the_processor(plain: gpu::InstanceDescriptor) -> Option<(gpu::Instance, gpu::Adapter)> {
    let drivers = processor_drivers();
    if drivers.is_empty() {
        return None;
    }
    let instance = with_direct_drivers(drivers, || gpu::Instance::new(plain));
    let adapter = pick(&instance, None, true).ok()?.adapter;
    Some((instance, adapter))
}

fn processor_drivers() -> Vec<PathBuf> {
    let env = |name: &str| std::env::var(name).ok();
    let width = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
    let library = |file: PathBuf| match parse_manifest_json(&std::fs::read(&file).ok()?, file.parent()?, width) {
        ParsedManifest::Library(path) => Some(path),
        _ => None,
    };
    icd_search_dirs(env, std::env::consts::ARCH)
        .into_iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|file| Some(file.ok()?.path()))
        .filter(|file| file.file_name().is_some_and(|name| name.to_string_lossy().starts_with("lvp_icd.")))
        .filter_map(library)
        .take(1)
        .collect()
}

fn helpful(error: String) -> String {
    if gpu::is_missing_adapter_error(&error) { format!("no Vulkan driver. {INSTALL}. ({error})") } else { error }
}
