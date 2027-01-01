//! Which GPU to draw with on Linux, and through which driver.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use rune_core::task::block_on;
use rune_gpu as gpu;
use rune_gpu::pick::vulkan_icd::discovery::{
    ParsedManifest, discover_candidate_libraries, has_override_env_process, icd_search_dirs, parse_manifest_json,
};
use rune_gpu::pick::{compositor_device_from_dev_t, compositor_instance, compositor_instance_for_device, pick};
use rune_gpu::vulkan::with_direct_drivers;

const INSTALL: &str = "Install Vulkan's loader (libvulkan.so.1) and the Vulkan driver of your graphics card, such as \
    vulkan-radeon, vulkan-intel, mesa-vulkan-drivers or nvidia-utils";

/// The compositor's GPU through its driver alone, as others that are installed take time and memory and wake a laptop's
/// second card. Where that can't be, or the user chose something else, all drivers are there to pick from, but not for a
/// process that was told what to draw with.
pub fn open() -> Result<(gpu::Instance, gpu::Adapter), String> {
    // Vulkan's loader can crash in one thread that asks for the extensions while another makes an instance.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let any = gpu::InstanceDescriptor::new_without_display_handle;
    // In a debug build Rune asks for Vulkan's checks, and all drivers with them. `VK_INSTANCE_LAYERS` still has both.
    let plain = || gpu::InstanceDescriptor { flags: gpu::InstanceFlags::empty(), ..any() };
    match crate::small::gpu() {
        None => {
            if let Some((instance, found)) = compositor_instance(plain()) {
                return Ok((instance, found.adapter));
            }
        }
        Some(Some(node)) => {
            let (major, minor) = (rustix::fs::major(node), rustix::fs::minor(node));
            let none = || format!("no Vulkan driver for the GPU of render node {major}:{minor}. {INSTALL}");
            return on_the_card(plain, node).ok_or_else(none);
        }
        Some(None) => {
            let none = "no Vulkan driver that draws without a GPU. Install lavapipe, such as vulkan-swrast or \
                mesa-vulkan-drivers";
            return on_the_processor(plain()).ok_or_else(|| none.into());
        }
    }
    let instance = gpu::Instance::new(any());
    let adapter = pick(&instance, None, true).map_err(helpful)?.adapter;
    Ok((instance, adapter))
}

/// The GPU with this render node, and no other.
fn on_the_card(plain: impl Fn() -> gpu::InstanceDescriptor, node: u64) -> Option<(gpu::Instance, gpu::Adapter)> {
    let card = compositor_device_from_dev_t(node)?;
    if let Some((instance, found)) = compositor_instance_for_device(plain(), &card) {
        return Some((instance, found.adapter));
    }
    // The environment names drivers, or a card, for all programs. Of those drivers one has to have this card.
    let instance = if has_override_env_process() {
        gpu::Instance::new(plain())
    } else {
        let drivers = discover_candidate_libraries(card.driver.as_deref()?).filter(|all| !all.is_empty())?;
        with_direct_drivers(drivers, || gpu::Instance::new(plain()))
    };
    let all = block_on(instance.enumerate_adapters(gpu::Backends::VULKAN));
    let found = all.into_iter().find(|a| {
        let info = a.get_info();
        match &card.pci {
            Some(pci) => info.device_pci_bus_id.eq_ignore_ascii_case(pci),
            None => info.device_type != gpu::DeviceType::Cpu,
        }
    })?;
    Some((instance, found))
}

/// Mesa's driver that needs no GPU, and no other.
fn on_the_processor(plain: gpu::InstanceDescriptor) -> Option<(gpu::Instance, gpu::Adapter)> {
    let drivers = processor_drivers();
    if drivers.is_empty() {
        return None;
    }
    let instance = with_direct_drivers(drivers, || gpu::Instance::new(plain));
    // The environment may name others too.
    let all = block_on(instance.enumerate_adapters(gpu::Backends::VULKAN));
    let adapter = all.into_iter().find(|a| a.get_info().device_type == gpu::DeviceType::Cpu)?;
    Some((instance, adapter))
}

/// Those that the environment names, as it is for a program in a sandbox, or else the first that is installed.
fn processor_drivers() -> Vec<PathBuf> {
    let env = |name: &str| std::env::var(name).ok();
    let width = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
    let library = |file: PathBuf| match parse_manifest_json(&std::fs::read(&file).ok()?, file.parent()?, width) {
        ParsedManifest::Library(path) => Some(path),
        _ => None,
    };
    let named = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"].into_iter().filter_map(std::env::var_os);
    if let Some(named) = named.into_iter().find(|files| !files.is_empty()) {
        return std::env::split_paths(&named).filter_map(library).collect();
    }
    // Those of another architecture don't always say so within.
    let own = if cfg!(target_arch = "powerpc64") { "ppc64le" } else { std::env::consts::ARCH };
    let names = ["lvp_icd.json".to_owned(), format!("lvp_icd.{own}.json")];
    icd_search_dirs(env, std::env::consts::ARCH)
        .into_iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|file| Some(file.ok()?.path()))
        .filter(|file| file.file_name().is_some_and(|name| names.iter().any(|own| name == own.as_str())))
        .filter_map(library)
        .take(1)
        .collect()
}

fn helpful(error: String) -> String {
    if gpu::is_missing_adapter_error(&error) { format!("no Vulkan driver. {INSTALL}. ({error})") } else { error }
}
