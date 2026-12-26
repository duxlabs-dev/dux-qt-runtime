//! Those of `Qt5Compat.GraphicalEffects` that are in use, written after what Qt documents of them.

use dux_engine::Engine;

const URI: &str = "Qt5Compat.GraphicalEffects";

macro_rules! file {
    ($name:literal) => {
        include_str!(concat!("../qml/GraphicalEffects/", $name))
    };
}

/// The text of a shader that comes with the runtime.
pub fn shader(url: &str) -> Option<&'static str> {
    Some(match url {
        "qrc:/effects/opacity_mask.frag" => file!("opacity_mask.frag"),
        "qrc:/effects/color_overlay.frag" => file!("color_overlay.frag"),
        "qrc:/effects/desaturate.frag" => file!("desaturate.frag"),
        "qrc:/effects/gaussian.frag" => file!("gaussian.frag"),
        "qrc:/effects/radial_gradient.frag" => file!("radial_gradient.frag"),
        _ => return None,
    })
}

pub fn register(e: &Engine) {
    let private = format!("{URI}.private");
    for (uri, name, source) in [
        (&*private, "SourceProxy", file!("SourceProxy.qml")),
        (&*private, "Blur", file!("Blur.qml")),
        (URI, "OpacityMask", file!("OpacityMask.qml")),
        (URI, "ColorOverlay", file!("ColorOverlay.qml")),
        (URI, "Desaturate", file!("Desaturate.qml")),
        (URI, "GaussianBlur", file!("GaussianBlur.qml")),
        (URI, "DropShadow", file!("DropShadow.qml")),
        (URI, "RadialGradient", file!("RadialGradient.qml")),
    ] {
        e.register_embedded(uri, name, &format!("qrc:/effects/{name}.qml"), source)
    }
}

#[test]
fn effect_shaders_compile() {
    for name in ["opacity_mask", "color_overlay", "desaturate", "gaussian", "radial_gradient"] {
        let source = shader(&format!("qrc:/effects/{name}.frag")).unwrap();
        dux_qsb::load(None, Some(source.as_bytes())).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
