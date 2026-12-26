import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 60 20", "wait 20", "release 60 20", "wait 20", "press 150 20", "wait 20", "release 150 20", "wait 20"]
    LoggedRange {
        onActiveFocusChanged: console.log("focus", activeFocus, first.handle.activeFocus, second.handle.activeFocus)
        first.value: 0.3
        second.value: 0.7
    }
}
