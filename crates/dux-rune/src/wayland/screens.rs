//! Outputs, as Qt's Wayland platform describes them.

use dux_scene::{AppEvent, Rect, Screen, Size};
use rune_wayland::protocol::{
    wl_output::{self, WlOutput},
    wl_registry::WlRegistry,
};
use rune_wayland::xdg::xdg_output::zv1::client::zxdg_output_v1::{self, ZxdgOutputV1};
use rune_wayland::{Connection, Dispatch, QueueHandle, WEnum};

use super::link::{Link, State};
use super::units;

#[derive(Clone, Debug, Default, PartialEq)]
struct Facts {
    name: String,
    make: String,
    model: String,
    at: (i32, i32),
    mode: (i32, i32),
    refresh: i32,
    mm: (i32, i32),
    scale: i32,
    /// By the numbers of the protocol.
    transform: u32,
    logical_at: Option<(i32, i32)>,
    logical: Option<(i32, i32)>,
}

impl Facts {
    /// Whether it stands on its side.
    fn turned(&self) -> bool {
        self.transform & 1 != 0
    }
}

pub(crate) struct Output {
    pub id: u32,
    pub wl: WlOutput,
    xdg: Option<ZxdgOutputV1>,
    next: Facts,
    /// As of the last `done`. Without one the output isn't known yet.
    now: Option<Facts>,
}

impl Output {
    pub fn bind(link: &Link, registry: &WlRegistry, id: u32, version: u32) -> Self {
        let wl: WlOutput = registry.bind(id, version.min(4), &link.qh, id);
        let xdg = link.outputs.as_ref().map(|m| m.get_xdg_output(&wl, &link.qh, id));
        Self { id, wl, xdg, next: Facts { scale: 1, ..Facts::default() }, now: None }
    }

    /// Device pixels to a logical one, fractions included, as windows on it will want.
    pub fn density(&self) -> f64 {
        let Some(f) = &self.now else { return 1.0 };
        let wide = if f.turned() { f.mode.1 } else { f.mode.0 };
        match f.logical {
            Some((w, _)) if w > 0 && wide > 0 => (f64::from(wide) / f64::from(w) * 120.0).round() / 120.0,
            _ => f64::from(f.scale),
        }
    }

    pub fn transform(&self) -> u32 {
        self.now.as_ref().map_or(0, |f| f.transform)
    }

    pub fn scale(&self) -> i32 {
        self.now.as_ref().map_or(1, |f| f.scale)
    }

    pub fn screen(&self) -> Option<Screen> {
        let f = self.now.as_ref()?;
        let (w, h) = f.logical.unwrap_or_else(|| {
            let (w, h) = if f.turned() { (f.mode.1, f.mode.0) } else { f.mode };
            (w / f.scale.max(1), h / f.scale.max(1))
        });
        let (x, y) = f.logical_at.unwrap_or(f.at);
        let side = |v: i32| units::inside(v, 0.0);
        // Qt leaves the corner as the compositor has it.
        let geometry = Rect::new(x.into(), y.into(), side(w), side(h));
        let physical_mm = match f.mm {
            (mm_w, mm_h) if mm_w > 0 && mm_h > 0 => Size::new(mm_w.into(), mm_h.into()),
            // Qt takes such a one for 100 dots to the inch.
            _ => Size::new(f64::from(w) * 0.254, f64::from(h) * 0.254),
        };
        Some(Screen {
            id: self.id.into(),
            name: f.name.clone(),
            manufacturer: f.make.clone(),
            model: f.model.clone(),
            serial: String::new(),
            geometry,
            // Wayland doesn't tell what panels take.
            available: geometry,
            scale: f64::from(f.scale) * units::zoom(),
            physical_mm,
            refresh_hz: if f.refresh > 0 { f64::from(f.refresh) / 1000.0 } else { 60.0 },
            // `Qt.LandscapeOrientation` or `Qt.PortraitOrientation`.
            orientation: if w >= h { 2 } else { 1 },
        })
    }

    pub fn release(&self) {
        if let Some(x) = &self.xdg {
            x.destroy();
        }
        if rune_wayland::Proxy::version(&self.wl) >= 3 {
            self.wl.release();
        }
    }
}

impl State {
    fn output(&self, id: u32, change: impl FnOnce(&mut Output)) {
        if let Some(o) = self.platform.outputs.borrow_mut().iter_mut().find(|o| o.id == id) {
            change(o);
        }
    }

    fn output_done(&self, id: u32) {
        let mut changed = false;
        self.output(id, |o| {
            changed = o.now.as_ref() != Some(&o.next);
            o.now = Some(o.next.clone());
        });
        if changed {
            self.platform.tell_places();
            self.platform.app_event(AppEvent::ScreensChanged);
        }
    }
}

impl Dispatch<WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        wl: &WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_output::Event as E;
        // `done` came with version 2.
        let alone = rune_wayland::Proxy::version(wl) < 2;
        match event {
            E::Geometry { x, y, physical_width, physical_height, make, model, transform, .. } => {
                state.output(*id, |o| {
                    o.next.at = (x, y);
                    o.next.mm = (physical_width, physical_height);
                    o.next.make = make;
                    o.next.model = model;
                    o.next.transform = transform.into();
                })
            }
            E::Mode { flags: WEnum::Value(flags), width, height, refresh }
                if flags.contains(wl_output::Mode::Current) =>
            {
                state.output(*id, |o| (o.next.mode, o.next.refresh) = ((width, height), refresh));
            }
            E::Scale { factor } => state.output(*id, |o| o.next.scale = factor),
            E::Name { name } => state.output(*id, |o| o.next.name = name),
            E::Done => state.output_done(*id),
            _ => {}
        }
        if alone {
            state.output_done(*id);
        }
    }
}

impl Dispatch<ZxdgOutputV1, u32> for State {
    fn event(
        state: &mut Self,
        xdg: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zxdg_output_v1::Event as E;
        match event {
            E::LogicalPosition { x, y } => state.output(*id, |o| o.next.logical_at = Some((x, y))),
            E::LogicalSize { width, height } => state.output(*id, |o| o.next.logical = Some((width, height))),
            E::Name { name } => state.output(*id, |o| o.next.name = name),
            // From version 3 on the `wl_output`'s own counts.
            E::Done if rune_wayland::Proxy::version(xdg) < 3 => state.output_done(*id),
            _ => {}
        }
    }
}
