import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["wheel 100 20 0 120", "wait 20", "wheel 100 20 0 -120", "wait 20", "wheel 100 20 120 0", "wait 20", "wheel 100 20 0 40", "wait 20"]
    LoggedSlider {
        onValueChanged: console.log("value", value.toFixed(3))
        value: 0.5
        wheelEnabled: true
    }
}
