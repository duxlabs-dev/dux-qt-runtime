import QtQuick
import QtQuick.Effects

Item {
    Rectangle { id: plain; width: 80; height: 40 }
    Rectangle { id: layered; width: 80; height: 40; layer.enabled: true }
    MultiEffect {
        id: fx
        width: 80; height: 40
        source: plain
        function show() {
            console.log(source === plain, source === layered, blurEnabled, blurMax, blurMultiplier, paddingRect, autoPaddingEnabled)
            const r = itemRect
            console.log(hasProxySource, r.x, r.y, r.width, r.height, fragmentShader.length, vertexShader.length)
        }
    }
    Component.onCompleted: {
        fx.show()
        fx.blurEnabled = true
        fx.show()
        fx.blurMax = 15
        fx.blurMultiplier = 0.5
        fx.paddingRect = Qt.rect(1,2,3,4)
        fx.show()
        fx.source = layered
        fx.show()
        fx.autoPaddingEnabled = false
        fx.show()
        fx.source = null
        fx.show()
        Qt.quit()
    }
}
