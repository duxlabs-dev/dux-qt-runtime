//! Types QML code only names: for their enums, or because an error should say why they can't be made.

use std::rc::Rc;

use dux_engine::{Engine, Native, Value, builtin::QT_OBJECT, class};
use dux_scene::Size;

use crate::drags::DRAG_AXIS;
use crate::image::{IMAGE_BASE, border_image::GRID};
use crate::item::ITEM;
use crate::screens::SCREEN_INFO;
use crate::touches::GESTURE_EVENT;

class! {
    pub COLOR_SPACE "ColorSpace", mod color_space {
        kind: Kind::Abstract("Element is not creatable.");
        props {}
        enums {
            "NamedColorSpace" { Unknown = 0, SRgb = 1, SRgbLinear = 2, AdobeRgb = 3, DisplayP3 = 4, ProPhotoRgb = 5 }
            "Primaries" scoped { Custom = 0, SRgb = 1, AdobeRgb = 2, DciP3D65 = 3, ProPhotoRgb = 4 }
            "TransferFunction" scoped { Custom = 0, Linear = 1, Gamma = 2, SRgb = 3, ProPhotoRgb = 4 }
        }
    }
}

class! {
    pub PAINTED_ITEM "PaintedItem": ITEM, mod painted_item {
        kind: Kind::Abstract("Cannot create instance of abstract class PaintedItem.");
        props {}
        enums {
            "RenderTarget" { Image = 0, FramebufferObject = 1, InvertedYFramebufferObject = 2 }
            "PerformanceHint" { FastFBOResizing = 1 }
        }
    }
}

class! {
    pub SHADER_EFFECT_MESH "ShaderEffectMesh": QT_OBJECT, mod shader_effect_mesh {
        kind: Kind::Abstract("Cannot create instance of abstract class ShaderEffectMesh.");
        props {}
    }
}

class! {
    pub BORDER_IMAGE_MESH "BorderImageMesh": SHADER_EFFECT_MESH, mod border_image_mesh {
        state: |m| {
            m.set_quiet(border_image_mesh::SIZE, Value::Size(Size::new(-1.0, -1.0)));
            Rc::new(Mesh)
        };
        props {
            BORDER "border": Ty::Group(&GRID), flag::READONLY | flag::CONSTANT;
            SIZE "size": Ty::Size;
            HORIZONTAL "horizontalTileMode": Ty::Enum("TileMode");
            VERTICAL "verticalTileMode": Ty::Enum("TileMode");
        }
        enums {
            "TileMode" { Stretch = 0, Repeat = 1, Round = 2 }
        }
    }
}

struct Mesh;

impl Native for Mesh {}

pub(crate) fn register(e: &Engine) {
    let all = [
        ("ColorSpace", &COLOR_SPACE),
        ("PaintedItem", &PAINTED_ITEM),
        ("ShaderEffectMesh", &SHADER_EFFECT_MESH),
        ("BorderImageMesh", &BORDER_IMAGE_MESH),
        ("DragAxis", &DRAG_AXIS),
        ("ScreenInfo", &SCREEN_INFO),
        ("GestureEvent", &GESTURE_EVENT),
        ("ImageBase", &IMAGE_BASE),
    ];
    e.register("QtQuick", &[], &all);
}
