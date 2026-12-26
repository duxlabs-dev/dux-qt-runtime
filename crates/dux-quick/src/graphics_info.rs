//! `GraphicsInfo`: which graphics API draws. Shaders come as Qt's compiled packs whatever it is.
use crate::host;
use dux_engine::{Engine, Native, Obj, class};
use dux_scene::GraphicsApi;
use std::rc::Rc;

class! {
    GRAPHICS_INFO "GraphicsInfo", mod graphics_info {
        kind: Kind::Abstract("GraphicsInfo is only available via attached properties");
        attached: INFO;
        enums {
            "GraphicsApi" { Unknown = 0, Software = 1, OpenVG = 2, OpenGL = 3, Direct3D11 = 4, Vulkan = 5, Metal = 6,
                Null = 7, Direct3D12 = 8, OpenGLRhi = 3, Direct3D11Rhi = 4, VulkanRhi = 5, MetalRhi = 6, NullRhi = 7 }
            "ShaderType" { UnknownShadingLanguage = 0, GLSL = 1, HLSL = 2, RhiShader = 3 }
            "ShaderCompilationType" { RuntimeCompilation = 1, OfflineCompilation = 2 }
            "ShaderSourceType" { ShaderSourceString = 1, ShaderSourceFile = 2, ShaderByteCode = 4 }
            "OpenGLContextProfile" { OpenGLNoProfile = 0, OpenGLCoreProfile = 1, OpenGLCompatibilityProfile = 2 }
            "RenderableType" { SurfaceFormatUnspecified = 0, SurfaceFormatOpenGL = 1, SurfaceFormatOpenGLES = 2 }
        }
    }
}

class! {
    INFO "QQuickGraphicsInfo", mod info {
        state: setup;
        props {
            API "api": Ty::Enum("GraphicsApi"), flag::READONLY | flag::FINAL;
            SHADER "shaderType": Ty::Enum("ShaderType"), flag::READONLY | flag::FINAL;
            COMPILATION "shaderCompilationType": Ty::Enum("ShaderCompilationType"), flag::READONLY | flag::FINAL;
            SOURCE "shaderSourceType": Ty::Enum("ShaderSourceType"), flag::READONLY | flag::FINAL;
            MAJOR "majorVersion": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(2.);
            MINOR "minorVersion": Ty::Int, flag::READONLY | flag::FINAL;
            PROFILE "profile": Ty::Enum("OpenGLContextProfile"), flag::READONLY | flag::FINAL;
            RENDERABLE "renderableType": Ty::Enum("RenderableType"), flag::READONLY | flag::FINAL;
        }
    }
}

struct Info;
impl Native for Info {}

fn setup(o: &Obj) -> Rc<dyn Native> {
    let api = host::platform(o.engine()).map(|p| p.graphics_api()).unwrap_or_default();
    let value = match api {
        GraphicsApi::Unknown => 0.,
        GraphicsApi::Software => 1.,
        GraphicsApi::OpenGl => 3.,
        GraphicsApi::Vulkan => 5.,
        GraphicsApi::Metal => 6.,
        GraphicsApi::Null => 7.,
        GraphicsApi::Direct3D12 => 8.,
    };
    o.set_quiet(info::API, value);
    if !matches!(api, GraphicsApi::Unknown | GraphicsApi::Software) {
        // ShaderEffect accepts offline shader packs on every GPU backend.
        o.set_quiet(info::SHADER, 3.);
        o.set_quiet(info::COMPILATION, 2.);
        o.set_quiet(info::SOURCE, 2.);
    }
    Rc::new(Info)
}

pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("GraphicsInfo", &GRAPHICS_INFO)]);
}
