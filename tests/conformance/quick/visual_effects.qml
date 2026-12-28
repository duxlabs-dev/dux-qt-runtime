import QtQuick
import QtQuick.Effects

Item {
    ShaderEffectSource { id: tex }
    ShaderEffect { id: shader }
    MultiEffect { id: multi; width: 100; height: 50; blurEnabled: true; blur: 0.5 }
    RectangularShadow { id: shadow; radius: 5 }
    Component.onCompleted: {
        console.log(tex.textureSize.width, tex.textureSize.height, layer.textureSize.width, layer.textureSize.height)
        console.log(tex.wrapMode,tex.format,tex.textureMirroring,tex.smooth,tex.live,tex.recursive)
        console.log(shader.status,shader.mesh.width,shader.mesh.height,shader.blending)
        console.log(layer.format,layer.textureMirroring,layer.smooth,layer.live,layer.samplerName)
        console.log(multi.itemRect.x,multi.itemRect.y,multi.itemRect.width,multi.itemRect.height,multi.blurMax)
        console.log(shadow.blur,shadow.topLeftRadius,shadow.cached)
        Qt.quit()
    }
}
