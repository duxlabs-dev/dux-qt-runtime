import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 100 20", "wait 20", "move 250 120", "wait 20", "move -50 120", "wait 20", "release -50 120", "wait 20"]
    LoggedSlider {
        onValueChanged: console.log("value", value.toFixed(3))
        onActiveFocusChanged: console.log("focus", activeFocus)
    }
}
