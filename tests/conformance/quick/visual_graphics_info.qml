import QtQuick

Window {
    id: win
    width: 120
    height: 80
    visible: true
    Item { id: child }
    Item { id: detached; parent: null }

    function report(info) {
        console.log(info.api, info.shaderType, info.shaderCompilationType, info.shaderSourceType,
                    info.majorVersion, info.minorVersion, info.profile, info.renderableType)
    }

    Component.onCompleted: {
        report(win.GraphicsInfo)
        report(child.GraphicsInfo)
        report(detached.GraphicsInfo)
        detached.parent = child
        report(detached.GraphicsInfo)
        detached.parent = null
        report(detached.GraphicsInfo)
        Qt.quit()
    }
}
