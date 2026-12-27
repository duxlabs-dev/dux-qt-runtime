//! `QT_SCALE_FACTOR`: how many of the desktop's units one of the scene's takes. Qt reads it once as well.

use std::sync::LazyLock;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use dux_scene::Rect;

pub(crate) fn zoom() -> f64 {
    static ZOOM: LazyLock<f64> = LazyLock::new(|| zoom_of(std::env::var("QT_SCALE_FACTOR").ok().as_deref()));
    *ZOOM
}

fn zoom_of(set: Option<&str>) -> f64 {
    set.and_then(|v| v.trim().parse().ok()).filter(|z: &f64| z.is_finite() && *z > 0.0).unwrap_or(1.0)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn times(r: Rect, k: f64) -> Rect {
    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k)
}

/// Qt keeps windows at whole units, which a factor doesn't by itself.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn whole(n: f64, k: f64) -> f64 {
    if k == 1.0 { n } else { n.round() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scale_factor_has_to_make_sense() {
        let got = [None, Some("1.5"), Some(" 2 "), Some("0"), Some("-1"), Some("nan"), Some("big")].map(zoom_of);
        assert_eq!(got, [1.0, 1.5, 2.0, 1.0, 1.0, 1.0, 1.0]);
    }
}
