import QtQuick

Item {
    id: root
    width: 130
    height: 90
    layer.enabled: true
    layer.samplerName: "input"
    layer.sourceRect: Qt.rect(-4, -6, 142, 106)
    layer.textureSize: Qt.size(284, 212)
    layer.smooth: true
    layer.live: false
    layer.effect: Item {
        property var input
        onWidthChanged: console.log("w",width)
        onHeightChanged: console.log("h",height)
        Component.onCompleted: {
            console.log("created", width, height, input !== null, input === root)
            if (input)
                console.log(input.sourceItem === root, input.smooth, input.live, input.textureSize.width,input.width,input.height,input.hideSource,input.visible,input.sourceRect.x)
        }
    }
    Component.onCompleted: {
        console.log("root", layer.enabled, layer.samplerName, layer.live)
        layer.enabled = false
        layer.enabled = true
        Qt.quit()
    }
}
