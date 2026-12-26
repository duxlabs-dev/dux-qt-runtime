import QtQuick
import "sliders"
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 100 20", "wait 20", "move 120 20", "wait 20", "move 150 20", "wait 20", "release 150 20", "wait 20"]
    LoggedSlider {
        onValueChanged: console.log("value", value.toFixed(3))
        stepSize: 0.3
        snapMode: T.Slider.SnapAlways
        live: false
    }
}
