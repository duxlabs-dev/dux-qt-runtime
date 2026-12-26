//! Blur behind windows, by the protocol compositors share or KDE's own.

use rune_wayland::delegate_noop;
use rune_wayland::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use rune_wayland::plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};
use rune_wayland::protocol::wl_surface::WlSurface;

use super::link::{Link, State};

pub(crate) enum Blur {
    Ext(ExtBackgroundEffectSurfaceV1),
    Kde(OrgKdeKwinBlur),
}

impl Blur {
    pub fn destroy(&self) {
        match self {
            Self::Ext(b) => b.destroy(),
            Self::Kde(b) => b.release(),
        }
    }
}

/// Belongs to the surface's next commit.
pub(crate) fn apply(link: &Link, surface: &WlSurface, blur: &mut Option<Blur>, rects: &[[i32; 4]]) {
    if rects.is_empty() {
        if let Some(old) = blur.take() {
            old.destroy();
            if let (Blur::Kde(_), Some(m)) = (old, &link.kde_blur) {
                m.unset(surface);
            }
        }
        return;
    }
    let region = link.region(rects);
    if let Some(m) = &link.blur {
        let on = blur.get_or_insert_with(|| Blur::Ext(m.get_background_effect(surface, &link.qh, ())));
        if let Blur::Ext(b) = on {
            b.set_blur_region(Some(&region));
        }
    } else if let Some(m) = &link.kde_blur {
        let on = blur.get_or_insert_with(|| Blur::Kde(m.create(surface, &link.qh, ())));
        if let Blur::Kde(b) = on {
            b.set_region(Some(&region));
            b.commit();
        }
    }
    region.destroy();
}

// Its only event says whether it blurs just now, which changes nothing here.
delegate_noop!(State: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(State: ignore ExtBackgroundEffectSurfaceV1);
delegate_noop!(State: ignore OrgKdeKwinBlurManager);
delegate_noop!(State: ignore OrgKdeKwinBlur);
