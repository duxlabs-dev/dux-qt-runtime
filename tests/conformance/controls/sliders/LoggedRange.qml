import QtQuick
import QtQuick.Templates as T

T.RangeSlider {
    id: r
    width: 200
    height: 40
    first.handle: Rectangle {
        x: r.first.visualPosition * 180
        width: 20
        height: 20
    }
    second.handle: Rectangle {
        x: r.second.visualPosition * 180
        width: 20
        height: 20
    }
    first.onMoved: console.log("first", first.value.toFixed(3))
    second.onMoved: console.log("second", second.value.toFixed(3))
    first.onPressedChanged: console.log("first is", first.pressed)
    second.onPressedChanged: console.log("second is", second.pressed)
}
