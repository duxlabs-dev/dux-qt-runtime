//! The connection to the compositor and the globals it offers.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune_wayland::ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;
use rune_wayland::globals::{GlobalList, GlobalListContents, registry_queue_init};
use rune_wayland::plasma::blur::client::org_kde_kwin_blur_manager::OrgKdeKwinBlurManager;
use rune_wayland::protocol::{
    wl_buffer::WlBuffer,
    wl_compositor::WlCompositor,
    wl_data_device_manager::WlDataDeviceManager,
    wl_region::WlRegion,
    wl_registry::{self, WlRegistry},
    wl_shm::WlShm,
};
use rune_wayland::wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;
use rune_wayland::wp::{
    cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
    presentation_time::client::wp_presentation::{self, WpPresentation},
    primary_selection::zv1::client::zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
    text_input::zv3::client::zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use rune_wayland::xdg::{
    activation::v1::client::xdg_activation_v1::XdgActivationV1,
    decoration::zv1::client::zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    foreign::zv2::client::zxdg_exporter_v2::ZxdgExporterV2,
    shell::client::xdg_wm_base::{self, XdgWmBase},
    xdg_output::zv1::client::zxdg_output_manager_v1::ZxdgOutputManagerV1,
};
use rune_wayland::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};

use super::RunePlatform;
use super::protocols::xdg_system_bell_v1::XdgSystemBellV1;

/// What events are dispatched to.
pub(crate) struct State {
    pub platform: Rc<RunePlatform>,
}

pub(crate) struct Link {
    pub conn: Connection,
    pub qh: QueueHandle<State>,
    pub globals: GlobalList,
    pub compositor: WlCompositor,
    pub wm: Option<XdgWmBase>,
    pub viewporter: Option<WpViewporter>,
    pub fractional: Option<WpFractionalScaleManagerV1>,
    pub decorations: Option<ZxdgDecorationManagerV1>,
    pub presentation: Option<WpPresentation>,
    pub outputs: Option<ZxdgOutputManagerV1>,
    pub layers: Option<ZwlrLayerShellV1>,
    pub blur: Option<ExtBackgroundEffectManagerV1>,
    pub kde_blur: Option<OrgKdeKwinBlurManager>,
    pub activation: Option<XdgActivationV1>,
    pub exporter: Option<ZxdgExporterV2>,
    pub bell: Option<XdgSystemBellV1>,
    pub shm: Option<WlShm>,
    /// Immutable pixels need no release before another surface can read them.
    pub clear_pixel: OnceCell<WlBuffer>,
    pub black_pixel: OnceCell<WlBuffer>,
    pub shapes: Option<WpCursorShapeManagerV1>,
    pub gestures: Option<ZwpPointerGesturesV1>,
    pub text_inputs: Option<ZwpTextInputManagerV3>,
    pub data: Option<WlDataDeviceManager>,
    pub primary: Option<ZwpPrimarySelectionDeviceManagerV1>,
    /// Presentation times are on `Instant`'s clock.
    monotonic: Cell<bool>,
}

impl Link {
    pub fn connect(conn: Option<Connection>) -> Result<(Rc<Self>, EventQueue<State>), String> {
        let conn =
            conn.map_or_else(Connection::connect_to_env, Ok).map_err(|e| format!("no Wayland compositor: {e}"))?;
        let (globals, queue) = registry_queue_init::<State>(&conn).map_err(|e| format!("no Wayland globals: {e}"))?;
        let qh = queue.handle();
        let link = Self {
            compositor: globals.bind(&qh, 4..=6, ()).map_err(|e| format!("wl_compositor: {e}"))?,
            wm: optional(&globals, &qh, 6),
            viewporter: optional(&globals, &qh, 1),
            fractional: optional(&globals, &qh, 1),
            decorations: optional(&globals, &qh, 1),
            presentation: optional(&globals, &qh, 1),
            outputs: optional(&globals, &qh, 3),
            layers: optional(&globals, &qh, 4),
            blur: optional(&globals, &qh, 1),
            kde_blur: optional(&globals, &qh, 1),
            activation: optional(&globals, &qh, 1),
            exporter: optional(&globals, &qh, 1),
            bell: optional(&globals, &qh, 1),
            shm: optional(&globals, &qh, 1),
            clear_pixel: OnceCell::new(),
            black_pixel: OnceCell::new(),
            shapes: optional(&globals, &qh, 1),
            gestures: optional(&globals, &qh, 3),
            text_inputs: optional(&globals, &qh, 1),
            data: optional(&globals, &qh, 3),
            primary: optional(&globals, &qh, 1),
            monotonic: Cell::new(false),
            conn,
            qh,
            globals,
        };
        Ok((Rc::new(link), queue))
    }

    pub fn region(&self, rects: &[[i32; 4]]) -> WlRegion {
        let region = self.compositor.create_region(&self.qh, ());
        for &[x, y, w, h] in rects {
            region.add(x, y, w, h);
        }
        region
    }

    /// A time the compositor gave, if its clock is ours.
    pub fn instant(&self, at: Duration) -> Option<Instant> {
        if !self.monotonic.get() {
            return None;
        }
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let ago = Duration::new(now.tv_sec as u64, now.tv_nsec as u32).checked_sub(at)?;
        Instant::now().checked_sub(ago)
    }
}

/// A global that a compositor may lack, at up to `version`.
pub(crate) fn optional<I>(globals: &GlobalList, qh: &QueueHandle<State>, version: u32) -> Option<I>
where
    I: Proxy + 'static,
    State: Dispatch<I, ()>,
{
    globals.bind(qh, 1..=version, ()).ok()
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version } => {
                state.platform.global_added(registry, name, &interface, version);
            }
            wl_registry::Event::GlobalRemove { name } => state.platform.global_removed(name),
            _ => {}
        }
    }
}

impl Dispatch<XdgWmBase, ()> for State {
    fn event(_: &mut Self, wm: &XdgWmBase, event: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<WpPresentation, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpPresentation,
        event: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = event
            && let Some(link) = state.platform.link()
        {
            link.monotonic.set(clk_id == rustix::time::ClockId::Monotonic as u32);
        }
    }
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlRegion);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore WpFractionalScaleManagerV1);
delegate_noop!(State: ignore ZxdgDecorationManagerV1);
delegate_noop!(State: ignore ZxdgOutputManagerV1);
delegate_noop!(State: ignore ZxdgExporterV2);
delegate_noop!(State: ignore XdgSystemBellV1);
