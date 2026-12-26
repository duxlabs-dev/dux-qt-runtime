//! What the compositor has to take pictures with. It writes a colour for each frame, or takes a buffer it can't write.

use std::os::fd::OwnedFd;
use std::sync::Arc;

use wayland_protocols::ext::{
    image_capture_source::v1::server::{
        ext_foreign_toplevel_image_capture_source_manager_v1::{self, ExtForeignToplevelImageCaptureSourceManagerV1},
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::{self, ExtOutputImageCaptureSourceManagerV1},
    },
    image_copy_capture::v1::server::{
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1;
use wayland_protocols_wlr::screencopy::v1::server::{
    zwlr_screencopy_frame_v1::{self, Flags, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
};
use wayland_server::protocol::{wl_buffer::WlBuffer, wl_shm};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum};

use super::server::{Server, global, nothing};

/// The memory behind a buffer.
#[derive(Default)]
pub struct Sheet {
    pub file: Option<Arc<OwnedFd>>,
    pub size: (i32, i32),
    pub stride: i32,
}

#[derive(Default)]
pub struct Shots {
    pub session: Option<ExtImageCopyCaptureSessionV1>,
    pub frame: Option<ExtImageCopyCaptureFrameV1>,
    pub wlr: Option<ZwlrScreencopyFrameV1>,
    pub into: Option<WlBuffer>,
    /// Every GPU buffer.
    pub refuses: bool,
    /// Answers for shared buffers wait here while there is a place for them.
    pub held: Option<Vec<(ZwpLinuxBufferParamsV1, WlBuffer)>>,
    /// What was asked, in order.
    pub asked: Vec<String>,
}

pub fn globals(h: &DisplayHandle, sessions: bool) {
    h.create_global::<Server, ZwlrScreencopyManagerV1, _>(3, ());
    if sessions {
        h.create_global::<Server, ExtImageCopyCaptureManagerV1, _>(1, ());
        h.create_global::<Server, ExtOutputImageCaptureSourceManagerV1, _>(1, ());
        h.create_global::<Server, ExtForeignToplevelImageCaptureSourceManagerV1, _>(1, ());
    }
}

impl Server {
    /// Fills the buffer that was given for a frame.
    pub fn paint(&mut self, bgra: [u8; 4]) {
        let buffer = self.shots.into.take().expect("a buffer");
        let sheet = buffer.data::<Sheet>().expect("one of ours");
        let of_a_pixel = &bgra[..(sheet.stride / sheet.size.0) as usize];
        let bytes = of_a_pixel.repeat((sheet.size.0 * sheet.size.1) as usize);
        rustix::io::pwrite(sheet.file.as_ref().expect("shared memory"), &bytes, 0).expect("a write");
    }

    pub fn session(&self) -> &ExtImageCopyCaptureSessionV1 {
        self.shots.session.as_ref().expect("a session")
    }

    pub fn wants(&self, size: (u32, u32), on_gpu: bool) {
        let s = self.session();
        s.buffer_size(size.0, size.1);
        if on_gpu {
            // Linear.
            s.dmabuf_format(u32::from_le_bytes(*b"AR24"), 0u64.to_ne_bytes().into());
        }
        s.shm_format(wl_shm::Format::Argb8888);
        s.done();
    }
}

pub fn is_shared(b: &WlBuffer) -> bool {
    b.data::<Sheet>().is_some_and(|s| s.file.is_some())
}

global!(
    ZwlrScreencopyManagerV1,
    ExtImageCopyCaptureManagerV1,
    ExtOutputImageCaptureSourceManagerV1,
    ExtForeignToplevelImageCaptureSourceManagerV1
);
nothing! {
    ExtImageCaptureSourceV1, String;
}

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: ext_output_image_capture_source_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let ext_output_image_capture_source_manager_v1::Request::CreateSource { source, .. } = request {
            init.init(source, "screen".into());
        }
    }
}

impl Dispatch<ExtForeignToplevelImageCaptureSourceManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtForeignToplevelImageCaptureSourceManagerV1,
        request: ext_foreign_toplevel_image_capture_source_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use ext_foreign_toplevel_image_capture_source_manager_v1::Request as R;
        if let R::CreateSource { source, .. } = request {
            init.init(source, "window".into());
        }
    }
}

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureManagerV1,
        request: ext_image_copy_capture_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let ext_image_copy_capture_manager_v1::Request::CreateSession { session, source, options } = request {
            let pointer = matches!(options, WEnum::Value(o) if o.contains(Options::PaintCursors));
            let of = source.data::<String>().expect("a source");
            s.shots.asked.push(format!("{of} {pointer}"));
            s.shots.session = Some(init.init(session, ()));
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureSessionV1,
        request: ext_image_copy_capture_session_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use ext_image_copy_capture_session_v1::Request as R;
        match request {
            R::CreateFrame { frame } => {
                if s.shots.frame.is_some() {
                    s.errors.insert("two frames at once".into());
                }
                s.shots.frame = Some(init.init(frame, ()));
            }
            R::Destroy => s.shots.asked.push("end".into()),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureFrameV1,
        request: ext_image_copy_capture_frame_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use ext_image_copy_capture_frame_v1::Request as R;
        match request {
            R::AttachBuffer { buffer } => s.shots.into = Some(buffer),
            R::DamageBuffer { x, y, width, height } => s.shots.asked.push(format!("damage {x},{y} {width}x{height}")),
            R::Capture => s.shots.asked.push("capture".into()),
            R::Destroy => s.shots.frame = None,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_screencopy_manager_v1::Request::CaptureOutput { frame, overlay_cursor, .. } = request {
            s.shots.asked.push(format!("frame {overlay_cursor}"));
            let frame = init.init(frame, ());
            frame.buffer(wl_shm::Format::Xrgb8888, 4, 2, 16);
            frame.buffer_done();
            s.shots.wlr = Some(frame);
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        frame: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwlr_screencopy_frame_v1::Request as R;
        let (what, buffer) = match request {
            R::Copy { buffer } => ("copy", buffer),
            R::CopyWithDamage { buffer } => ("copy what changed", buffer),
            _ => return,
        };
        s.shots.asked.push(what.into());
        s.shots.into = Some(buffer);
        s.paint([0, 0, 255, 0]);
        frame.flags(Flags::YInvert);
        frame.ready(0, 0, 0);
    }
}
