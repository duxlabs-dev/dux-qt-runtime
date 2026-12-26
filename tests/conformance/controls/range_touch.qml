import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["touch press 1 60 20", "wait 20", "touch move 1 66 20", "wait 20", "touch move 1 72 20", "wait 20", "touch move 1 80 20", "wait 20", "touch release 1 80 20", "wait 20"]
    LoggedRange {
        onActiveFocusChanged: console.log("focus", activeFocus, first.handle.activeFocus, second.handle.activeFocus)
        first.value: 0.3
        second.value: 0.7
    }
}
