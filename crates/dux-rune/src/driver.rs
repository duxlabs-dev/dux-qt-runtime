//! Which GPU to draw with on Linux, and through which driver.

use std::sync::{Mutex, PoisonError};

use rune_gpu as gpu;
use rune_gpu::pick::{compositor_instance, pick};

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
    if let Some((instance, found)) = compositor_instance(plain) {
        return Ok((instance, found.adapter));
    }
    let instance = gpu::Instance::new(any());
    let adapter = pick(&instance, None, true).map_err(helpful)?.adapter;
    Ok((instance, adapter))
}

fn helpful(error: String) -> String {
    if gpu::is_missing_adapter_error(&error) { format!("no Vulkan driver. {INSTALL}. ({error})") } else { error }
}
