//! Memory of our GPU that a compositor can draw into, or show, and that of a decoder.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_int, c_void};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::sync::Arc;
use std::time::Duration;

use rune_gpu::{self as gpu, Device, vk};
use rune_media_surface::native_surface::linux::{
    DRM_FORMAT_ABGR8888, DRM_FORMAT_ABGR2101010, DRM_FORMAT_ARGB8888, DRM_FORMAT_XBGR8888, DRM_FORMAT_XBGR2101010,
    DRM_FORMAT_XRGB8888, DmabufBuffer, DmabufPlane, import_formats_for_device,
};
use rune_wayland::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1;

use crate::gpu::{FORMAT, finish};
use crate::render::planes::Depth;

/// What we take, the best first: those with alpha show what is translucent.
const FORMATS: [(u32, vk::Format); 6] = [
    (DRM_FORMAT_ARGB8888, vk::Format::B8G8R8A8_UNORM),
    (DRM_FORMAT_ABGR8888, vk::Format::R8G8B8A8_UNORM),
    (DRM_FORMAT_XRGB8888, vk::Format::B8G8R8A8_UNORM),
    (DRM_FORMAT_XBGR8888, vk::Format::R8G8B8A8_UNORM),
    (DRM_FORMAT_ABGR2101010, vk::Format::A2B10G10R10_UNORM_PACK32),
    (DRM_FORMAT_XBGR2101010, vk::Format::A2B10G10R10_UNORM_PACK32),
];
/// How others have an image.
const GENERAL: u32 = vk::ImageLayout::GENERAL.as_raw() as u32;
/// For the GPU to draw a picture that windows wait for.
const SOON: Duration = Duration::from_secs(2);
/// `VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT`.
const COLOR_ATTACHMENT: vk::FormatFeatureFlags = vk::FormatFeatureFlags::from_raw(0x80);
const DMA_BUF: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;

#[repr(C)]
struct ModifierList {
    s_type: vk::StructureType,
    p_next: *const c_void,
    count: u32,
    modifiers: *const u64,
}

#[repr(C)]
struct ModifierProperties {
    s_type: vk::StructureType,
    p_next: *mut c_void,
    modifier: u64,
}

#[repr(C)]
struct ExportInfo {
    s_type: vk::StructureType,
    p_next: *const c_void,
    types: vk::ExternalMemoryHandleTypeFlags,
}

#[repr(C)]
struct FdInfo {
    s_type: vk::StructureType,
    p_next: *const c_void,
    memory: vk::DeviceMemory,
    kind: vk::ExternalMemoryHandleTypeFlags,
}

#[repr(C)]
struct Subresource {
    aspect: vk::ImageAspectFlags,
    level: u32,
    layer: u32,
}

type Function = unsafe extern "system" fn();
type GetModifier = unsafe extern "system" fn(vk::DeviceHandle, vk::Image, *mut ModifierProperties) -> i32;
type GetLayout = unsafe extern "system" fn(vk::DeviceHandle, vk::Image, *const Subresource, *mut vk::SubresourceLayout);
type GetFd = unsafe extern "system" fn(vk::DeviceHandle, *const FdInfo, *mut c_int) -> i32;

pub(super) struct Exporter {
    device: Device,
    /// The device's files in `/dev/dri`.
    nodes: Option<gpu::DrmNodeIds>,
    /// As far as is known. Memory of another GPU can take a compositor down.
    pub is_the_compositors: bool,
    /// What the device can draw from, with one plane.
    formats: Vec<(u32, u64)>,
    /// What the device can draw from, also where a driver adds planes of its own for how the pixels are compressed.
    sampled: Vec<(u32, u64)>,
    /// The layouts of [`FORMAT`] it can draw into, and their planes.
    drawn: Vec<(u64, u32)>,
    /// The layouts of a video's planes it can copy from, each by itself, for [`Depth::Eight`] and [`Depth::Ten`].
    planes: [Vec<u64>; 2],
    modifier: GetModifier,
    layout: GetLayout,
    fd: GetFd,
}

/// An image without its memory, or with it.
struct Image(vk::Device, vk::Image, Option<vk::DeviceMemory>);

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: nothing else has this image, and the GPU never used it or is done with it.
        unsafe { self.0.destroy_image(self.1) };
        if let Some(memory) = self.2 {
            // SAFETY: the image that was bound to it is gone. An exported file keeps the memory itself.
            unsafe { self.0.free_memory(memory) };
        }
    }
}

impl Exporter {
    /// `None` where this GPU or its driver can't share memory so that both sides know its layout.
    pub fn new(adapter: &gpu::Adapter, device: &Device) -> Option<Self> {
        if !device.has_external_memory_dma_buf() || !device.has_image_drm_format_modifier() {
            return None;
        }
        let (instance, get) = (device.try_raw_vk_instance()?, device.try_raw_vk_get_instance_proc_addr()?);
        // SAFETY: a live instance and a string that ends with a nul.
        let find = |name: &CStr| unsafe { get(instance.handle(), name.as_ptr()) };
        let modifier = find(c"vkGetImageDrmFormatModifierPropertiesEXT")?;
        let layout = find(c"vkGetImageSubresourceLayout")?;
        let fd = find(c"vkGetMemoryFdKHR")?;
        let sampled = import_formats_for_device(device);
        use vk::FormatFeatureFlags as F;
        let of = |vk: vk::Format, able| one_plane(device, vk, able).unwrap_or_default();
        let single: Vec<_> = FORMATS.iter().map(|(f, vk)| (*f, of(*vk, F::SAMPLED_IMAGE))).collect();
        let both = |luma, chroma| {
            let [mut planes, chroma] = [luma, chroma].map(|f| of(f, F::TRANSFER_SRC | F::SAMPLED_IMAGE));
            planes.retain(|m| chroma.contains(m));
            planes
        };
        let ten = device
            .features()
            .contains(gpu::Features::TEXTURE_FORMAT_16BIT_NORM)
            .then(|| both(vk::Format::R16_UNORM, vk::Format::R16G16_UNORM));
        let planes = [both(vk::Format::R8_UNORM, vk::Format::R8G8_UNORM), ten.unwrap_or_default()];
        let mut formats = sampled.clone();
        formats.retain(|(f, m)| single.iter().any(|(of, all)| of == f && all.contains(m)));
        let ours = adapter.get_info().device_pci_bus_id;
        Some(Self {
            device: device.clone(),
            nodes: adapter.drm_node_ids(),
            is_the_compositors: same_place(&ours, gpu::pick::compositor_pci().as_deref()),
            formats,
            sampled,
            drawn: layouts(device, vk::Format::B8G8R8A8_UNORM, COLOR_ATTACHMENT).unwrap_or_default(),
            planes,
            // SAFETY: the function of this name has this signature.
            modifier: unsafe { std::mem::transmute::<Function, GetModifier>(modifier) },
            // SAFETY: as above.
            layout: unsafe { std::mem::transmute::<Function, GetLayout>(layout) },
            // SAFETY: as above.
            fd: unsafe { std::mem::transmute::<Function, GetFd>(fd) },
        })
    }

    /// Whether this number names our GPU, by whichever of its files.
    pub fn is_on(&self, device: u64) -> bool {
        may_be(self.nodes, device)
    }

    /// What it can draw from.
    pub fn sampled(&self) -> &[(u32, u64)] {
        &self.sampled
    }

    /// Whether it can draw into this layout, with however many planes.
    pub fn draws(&self, modifier: u64) -> bool {
        self.drawn.iter().any(|(m, _)| *m == modifier)
    }

    /// The number of its file that needs no rights to the screen.
    pub fn render_node(&self) -> Option<(u32, u32)> {
        let (major, minor) = self.nodes?.render?;
        Some((major.try_into().ok()?, minor.try_into().ok()?))
    }

    /// The best format of `offered` that we can draw from, with the layouts both sides know.
    pub fn choose(&self, offered: &[(u32, u64)]) -> Option<(u32, Vec<u64>)> {
        FORMATS.iter().find_map(|(format, _)| {
            let both = offered.iter().filter(|o| o.0 == *format && self.formats.contains(o));
            let modifiers: Vec<_> = both.map(|(_, m)| *m).collect();
            (!modifiers.is_empty()).then_some((*format, modifiers))
        })
    }

    /// A buffer, and what a compositor has to know of it.
    pub fn allocate(&self, size: (u32, u32), of: (u32, &[u64])) -> Result<Export, String> {
        let (_, shared) = self.make(size, of, vk::ImageUsageFlags::SAMPLED)?;
        let fd = shared.fd.try_clone().map_err(|e| e.to_string())?;
        let Shared { offset, stride, modifier, .. } = shared;
        let buffer = DmabufBuffer::new(DmabufPlane { fd, offset, stride, modifier }, size.into(), of.0)?;
        Ok(Export { buffer: Arc::new(buffer), shared })
    }

    fn pictured(&self, opaque: bool, offered: &[(u32, u64)]) -> (u32, Vec<u64>) {
        let format = if opaque { DRM_FORMAT_XRGB8888 } else { DRM_FORMAT_ARGB8888 };
        let ours = offered.iter().filter(|(f, m)| *f == format && self.drawn.contains(&(*m, 1)));
        (format, ours.map(|(_, m)| *m).collect())
    }

    /// Whether [`Self::picture`] has a layout to draw in.
    pub fn can_picture(&self, opaque: bool, offered: &[(u32, u64)]) -> bool {
        !self.pictured(opaque, offered).1.is_empty()
    }

    /// A picture for a compositor that reads these layouts, drawn once by `draw`. By the end it is there. `None` if
    /// we can't draw in any of them.
    pub fn picture(
        &self,
        size: (u32, u32),
        opaque: bool,
        offered: &[(u32, u64)],
        draw: impl FnOnce(&gpu::Texture, &mut dyn FnMut(&mut gpu::CommandEncoder)),
    ) -> Option<Result<(u32, Shared), String>> {
        let (format, modifiers) = self.pictured(opaque, offered);
        let drawn = || self.drawn_as(size, (format, &modifiers), draw).map(|shared| (format, shared));
        (!modifiers.is_empty()).then(drawn)
    }

    /// As [`Self::picture`], in one of these layouts.
    pub fn drawn_as(
        &self,
        size: (u32, u32),
        of: (u32, &[u64]),
        draw: impl FnOnce(&gpu::Texture, &mut dyn FnMut(&mut gpu::CommandEncoder)),
    ) -> Result<Shared, String> {
        let (image, shared) = self.make(size, of, vk::ImageUsageFlags::COLOR_ATTACHMENT)?;
        let desc = gpu::TextureDescriptor {
            label: Some("dux still"),
            size: gpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        let (none, components) = (vk::ImageLayout::UNDEFINED, vk::ComponentMapping::default());
        // SAFETY: a live image of this device that is as described and was never used. It goes after the GPU is done.
        let texture =
            unsafe { self.device.texture_from_vk_image_with_components(image.1, &desc, None, components, none) };
        draw(&texture, &mut |encoder| {
            let give = gpu::ExternalBarrierOp::Release { dst_queue: self.others(), new_layout: GENERAL };
            // SAFETY: a live image of this device that was drawn into and is ours. It is made for others to have.
            unsafe { encoder.record_external_image_barrier(&texture, give) };
        });
        drop(texture);
        if let Err(e) = finish(&self.device, SOON) {
            // The GPU may still have it.
            let _leaked = std::mem::ManuallyDrop::new(image);
            return Err(e);
        }
        Ok(shared)
    }

    /// Whom an image goes to and comes from.
    fn others(&self) -> gpu::ExternalQueueFamily {
        if self.device.has_queue_family_foreign() {
            gpu::ExternalQueueFamily::Foreign
        } else {
            gpu::ExternalQueueFamily::External
        }
    }

    /// The layouts that a decoder's pictures in NV12 or, of ten bits, in P010 can have.
    pub fn for_video(&self, depth: Depth) -> &[u64] {
        &self.planes[usize::from(depth == Depth::Ten)]
    }

    /// One plane of a decoder's picture, to copy from: R8 or R16 for the brightness, or RG8 or RG16 for the colour.
    pub fn plane(
        &self,
        file: &OwnedFd,
        (offset, stride, modifier): (u32, u32, u64),
        size: (u32, u32),
        format: gpu::TextureFormat,
    ) -> Result<gpu::Texture, String> {
        let layout = vk::SubresourceLayout { offset: offset.into(), row_pitch: stride.into(), ..Default::default() };
        let explicit = vk::ImageDrmFormatModifierExplicitCreateInfoEXT {
            drm_format_modifier: modifier,
            drm_format_modifier_plane_count: 1,
            p_plane_layouts: &raw const layout,
            ..Default::default()
        };
        let shared = vk::ExternalMemoryImageCreateInfo {
            p_next: (&raw const explicit).cast(),
            handle_types: DMA_BUF,
            ..Default::default()
        };
        let vk_format = match format {
            gpu::TextureFormat::R8Unorm => vk::Format::R8_UNORM,
            gpu::TextureFormat::Rg8Unorm => vk::Format::R8G8_UNORM,
            gpu::TextureFormat::R16Unorm => vk::Format::R16_UNORM,
            gpu::TextureFormat::Rg16Unorm => vk::Format::R16G16_UNORM,
            other => return Err(format!("no plane is in {other:?}")),
        };
        let info = image_info(&shared, vk_format, size, vk::ImageUsageFlags::TRANSFER_SRC);
        let file = file.try_clone().map_err(|e| e.to_string())?;
        let (image, _) = self.image(&info, Some(file)).map_err(|e| format!("a decoder's picture: {e}"))?;
        let desc = gpu::TextureDescriptor {
            label: Some("dux decoded"),
            size: gpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage: gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let raw = image.1;
        // Once the texture is gone and the GPU is done with it.
        let end = Box::new(move || drop(image));
        let (layout, components) = (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ComponentMapping::default());
        // SAFETY: a live image of this device that is as described. `read` has it in that layout for every use.
        Ok(unsafe { self.device.texture_from_vk_image_with_components(raw, &desc, Some(end), components, layout) })
    }

    /// Has `copy` copy from planes that their decoder is done with, which gets them back after that.
    pub fn read(
        &self,
        planes: [&gpu::Texture; 2],
        encoder: &mut gpu::CommandEncoder,
        copy: impl FnOnce(&mut gpu::CommandEncoder),
    ) {
        let take = gpu::ExternalBarrierOp::Acquire {
            src_queue: self.others(),
            old_layout: GENERAL,
            new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL.as_raw() as u32,
            dst_stage: vk::PipelineStageFlags::TRANSFER.as_raw(),
            dst_access: vk::AccessFlags::TRANSFER_READ.as_raw(),
        };
        let give = gpu::ExternalBarrierOp::Release { dst_queue: self.others(), new_layout: GENERAL };
        let turn = |encoder: &mut gpu::CommandEncoder, op| {
            for p in planes {
                // SAFETY: a live image of this device in memory that others gave us, and `op` is what is due next.
                unsafe { encoder.record_external_image_barrier(p, op) };
            }
        };
        turn(encoder, take);
        copy(encoder);
        turn(encoder, give);
    }

    /// Memory that others can open, and an image in it.
    fn make(
        &self,
        size: (u32, u32),
        (format, modifiers): (u32, &[u64]),
        usage: vk::ImageUsageFlags,
    ) -> Result<(Image, Shared), String> {
        let fault = |what: &'static str| move |e| format!("no shared {what}: {e}");
        let vk_format = FORMATS.iter().find(|(f, _)| *f == format).ok_or("an unknown format")?.1;
        let list = ModifierList {
            s_type: vk::StructureType(1_000_158_003),
            p_next: std::ptr::null(),
            count: modifiers.len() as u32,
            modifiers: modifiers.as_ptr(),
        };
        let shared = vk::ExternalMemoryImageCreateInfo {
            p_next: (&raw const list).cast(),
            handle_types: DMA_BUF,
            ..Default::default()
        };
        let info = image_info(&shared, vk_format, size, usage);
        let (image, memory) = self.image(&info, None)?;
        let raw = image.0.handle();

        let mut chosen =
            ModifierProperties { s_type: vk::StructureType(1_000_158_005), p_next: std::ptr::null_mut(), modifier: 0 };
        // SAFETY: a live image that has a modifier, and room for the answer.
        let modifier = match unsafe { (self.modifier)(raw, image.1, &raw mut chosen) } {
            0 => chosen.modifier,
            e => return Err(fault("layout")(vk::Result(e))),
        };
        let count = self.drawn.iter().find(|(m, _)| *m == modifier).map_or(1, |(_, planes)| *planes);
        let too_far = |_| "its layout is out of range".to_owned();
        let lies = |aspect| {
            let part = Subresource { aspect, level: 0, layer: 0 };
            let mut layout = vk::SubresourceLayout::default();
            // SAFETY: a live image whose modifier has this plane, and room for the answer.
            unsafe { (self.layout)(raw, image.1, &raw const part, &raw mut layout) };
            Ok::<_, String>((layout.offset.try_into().map_err(too_far)?, layout.row_pitch.try_into().map_err(too_far)?))
        };
        let (offset, stride) = lies(vk::ImageAspectFlags::MEMORY_PLANE_0_EXT)?;
        let more = [
            vk::ImageAspectFlags::MEMORY_PLANE_1_EXT,
            vk::ImageAspectFlags::MEMORY_PLANE_2_EXT,
            vk::ImageAspectFlags::MEMORY_PLANE_3_EXT,
        ];
        let more = more.into_iter().take(count.saturating_sub(1) as usize).map(lies).collect::<Result<_, _>>()?;
        let ask = FdInfo { s_type: vk::StructureType(1_000_074_002), p_next: std::ptr::null(), memory, kind: DMA_BUF };
        let mut fd = -1;
        // SAFETY: memory that was allocated to be exported as this, and room for the answer.
        let fd = match unsafe { (self.fd)(raw, &raw const ask, &raw mut fd) } {
            // SAFETY: a new descriptor that is ours.
            0 => unsafe { OwnedFd::from_raw_fd(fd) },
            e => return Err(fault("file")(vk::Result(e))),
        };
        Ok((image, Shared { fd, offset, stride, modifier, more }))
    }

    /// An image in the memory of `file`, or in new memory that others can open.
    fn image(&self, info: &vk::ImageCreateInfo, file: Option<OwnedFd>) -> Result<(Image, vk::DeviceMemory), String> {
        let fault = |what: &'static str| move |e| format!("no {what}: {e}");
        let raw = self.device.try_raw_vk_device().ok_or("not on Vulkan")?;
        // SAFETY: the callers' chains live on their stacks, and the device has the extensions for all of them.
        let image = unsafe { raw.create_image(info) }.map_err(fault("image"))?;
        let mut image = Image(raw.clone(), image, None);
        // SAFETY: a live image of this device.
        let needs = unsafe { raw.get_image_memory_requirements(image.1) };
        let mut able = vk::MemoryFdPropertiesKHR { memory_type_bits: u32::MAX, ..Default::default() };
        if let Some(file) = &file {
            if rustix::fs::seek(file, rustix::fs::SeekFrom::End(0)).map_err(|e| e.to_string())? < needs.size {
                return Err("it is larger than its memory".into());
            }
            // SAFETY: an open file, and room for the answer.
            unsafe { raw.get_memory_fd_properties(DMA_BUF, file.as_raw_fd(), &mut able) }.map_err(fault("memory"))?;
        }
        let export = ExportInfo { s_type: vk::StructureType(1_000_072_002), p_next: std::ptr::null(), types: DMA_BUF };
        let import = file.as_ref().map(|f| vk::ImportMemoryFdInfoKHR {
            handle_type: DMA_BUF,
            fd: f.as_raw_fd(),
            ..Default::default()
        });
        let dedicated = vk::MemoryDedicatedAllocateInfo {
            p_next: import.as_ref().map_or((&raw const export).cast(), |i| std::ptr::from_ref(i).cast()),
            image: image.1,
            ..Default::default()
        };
        let memory = vk::MemoryAllocateInfo {
            p_next: (&raw const dedicated).cast(),
            allocation_size: needs.size,
            memory_type_index: self
                .memory_type(needs.memory_type_bits & able.memory_type_bits)
                .ok_or("no memory of its kind")?,
            ..Default::default()
        };
        // SAFETY: the chain lives on this stack, and the image is the one the memory is for.
        let memory = unsafe { raw.allocate_memory(&memory) }.map_err(fault("memory"))?;
        image.2 = Some(memory);
        // The file is the driver's now.
        _ = file.map(IntoRawFd::into_raw_fd);
        // SAFETY: neither is bound yet, and the memory is as large as the image asked.
        unsafe { raw.bind_image_memory(image.1, memory, 0) }.map_err(fault("memory"))?;
        Ok((image, memory))
    }

    fn memory_type(&self, allowed: u32) -> Option<u32> {
        let (instance, physical) = (self.device.try_raw_vk_instance()?, self.device.try_raw_physical_device()?);
        // SAFETY: asks a live device what it has.
        let has = unsafe { instance.get_physical_device_memory_properties(physical) };
        let fits = |i: &u32| allowed & (1 << i) != 0;
        let near =
            |i: &u32| has.memory_types[*i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL);
        let all = || (0..has.memory_type_count).filter(fits);
        all().find(near).or_else(|| all().next())
    }
}

/// Holds the address of `shared`, which has to outlive its use.
fn image_info(
    shared: &vk::ExternalMemoryImageCreateInfo,
    format: vk::Format,
    size: (u32, u32),
    usage: vk::ImageUsageFlags,
) -> vk::ImageCreateInfo {
    vk::ImageCreateInfo {
        p_next: (&raw const *shared).cast(),
        image_type: vk::ImageType::TYPE_2D,
        format,
        extent: vk::Extent3D { width: size.0, height: size.1, depth: 1 },
        mip_levels: 1,
        array_layers: 1,
        samples: vk::SampleCountFlags::TYPE_1,
        tiling: vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT,
        usage,
        sharing_mode: vk::SharingMode::EXCLUSIVE,
        initial_layout: vk::ImageLayout::UNDEFINED,
        ..Default::default()
    }
}

pub(super) struct Export {
    pub buffer: Arc<DmabufBuffer>,
    pub shared: Shared,
}

/// Where an image lies in the memory of a file.
pub(super) struct Shared {
    pub fd: OwnedFd,
    pub offset: u32,
    pub stride: u32,
    pub modifier: u64,
    /// Where the driver's own planes lie, if its layout has any.
    pub more: Vec<(u32, u32)>,
}

impl Shared {
    pub fn add_to(&self, params: &ZwpLinuxBufferParamsV1) {
        let (high, low) = ((self.modifier >> 32) as u32, self.modifier as u32);
        params.add(self.fd.as_fd(), 0, self.offset, self.stride, high, low);
    }
}

/// Whether two GPUs are in one place on the bus, or could be.
fn same_place(ours: &str, theirs: Option<&str>) -> bool {
    ours.is_empty() || theirs.is_none_or(|t| t.eq_ignore_ascii_case(ours))
}

/// Whether `device` is one of a GPU's files, or could be one that its driver doesn't tell of.
fn may_be(nodes: Option<gpu::DrmNodeIds>, device: u64) -> bool {
    let Some(nodes) = nodes else { return true };
    let number = (rustix::fs::major(device).into(), rustix::fs::minor(device).into());
    [nodes.primary, nodes.render].into_iter().any(|n| n.is_none_or(|n| n == number))
}

/// The modifiers of a format that keep it in one plane, with which the device is able to do this.
fn one_plane(device: &Device, format: vk::Format, able: vk::FormatFeatureFlags) -> Option<Vec<u64>> {
    let all = layouts(device, format, able)?;
    Some(all.into_iter().filter(|(_, planes)| *planes == 1).map(|(m, _)| m).collect())
}

/// The modifiers of a format with which the device is able to do this, and the planes of each.
fn layouts(device: &Device, format: vk::Format, able: vk::FormatFeatureFlags) -> Option<Vec<(u64, u32)>> {
    let (instance, physical) = (device.try_raw_vk_instance()?, device.try_raw_physical_device()?);
    let ask = |list: &mut vk::DrmFormatModifierPropertiesListEXT| {
        let mut answer =
            vk::FormatProperties2 { p_next: std::ptr::from_mut(list).cast(), ..vk::FormatProperties2::default() };
        // SAFETY: asks a live device, with a chain that lives on this stack.
        unsafe { instance.get_physical_device_format_properties2(physical, format, &mut answer) };
    };
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    ask(&mut list);
    let mut all = vec![vk::DrmFormatModifierPropertiesEXT::default(); list.drm_format_modifier_count as usize];
    list.p_drm_format_modifier_properties = all.as_mut_ptr();
    ask(&mut list);
    all.truncate(list.drm_format_modifier_count as usize);
    all.retain(|m| m.drm_format_modifier_tiling_features.contains(able));
    Some(all.iter().map(|m| (m.drm_format_modifier, m.drm_format_modifier_plane_count)).collect())
}

#[test]
fn another_gpus_files_are_told_from_ours() {
    let device = |minor| rustix::fs::makedev(226, minor);
    let ours = |primary, render| Some(gpu::DrmNodeIds { primary, render });
    let both = ours(Some((226, 1)), Some((226, 128)));
    assert_eq!([1, 128, 0, 129].map(|m| may_be(both, device(m))), [true, true, false, false]);
    assert_eq!(["0000:64:00.0", "0000:65:00.0"].map(|p| same_place("0000:64:00.0", Some(p))), [true, false]);
    assert!(same_place("", Some("0000:64:00.0")) && same_place("0000:64:00.0", None));
    assert!(may_be(None, device(129)) && may_be(ours(None, Some((226, 128))), device(0)));
}
