import QtQuick

QtObject {
    Component.onCompleted: {
        for (let c of [Qt.rgba(.1,.2,.3,.4),Qt.hsla(.4,.8,.5,.5),Qt.hsva(.3,.6,.7,.8),Qt.lighter("#369"),Qt.darker("#369"),Qt.tint("#369","#80ff0000")]) {
            console.log(c,c.r,c.g,c.b,c.a,c.hsvHue,c.hsvSaturation,c.hsvValue,c.hslLightness)
        }
        Qt.quit()
    }
}
