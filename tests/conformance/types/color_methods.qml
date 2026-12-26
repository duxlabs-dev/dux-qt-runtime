import QtQuick

QtObject {
    Component.onCompleted: {
        const c = Qt.rgba(0.25, 0.5, 0.75, 0.3)
        console.log(c, c.rgba, c.r, c.g, c.b, c.a, c.hslHue, c.hsvSaturation)
        console.log(c.alpha(0.5), c.lighter(), c.darker(), c.tint("#80ff0000"), c.toString())
        Qt.quit()
    }
}
