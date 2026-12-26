import QtQuick
import "sliders"

Window {
    visible: true
    Component.onCompleted: console.log("no change")
    width: 200
    height: 200
    property var input: ["wheel 60 20 0 120", "wait 20", "wheel 140 20 0 -120", "wait 20", "wheel 60 20 120 0", "wait 20"]
    LoggedRange {
        first.value: 0.3
        second.value: 0.7
        wheelEnabled: true
    }
}
