import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20", "wait 20", "move 40 20", "wait 20", "release 40 20", "wait 20"]
    LoggedRange {
        onActiveFocusChanged: console.log("focus", activeFocus, first.handle.activeFocus, second.handle.activeFocus)
        first.value: 0.5
        second.value: 0.5
    }
}
