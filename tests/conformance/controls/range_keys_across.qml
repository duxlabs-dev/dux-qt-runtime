import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["wait 20", "key Right", "wait 10", "key Up", "wait 10", "key Left", "wait 10", "key Down", "wait 10", "key End", "wait 10", "key Home", "wait 10", "key PageUp", "wait 10", "key PageDown", "wait 10"]
    LoggedRange {
        focus: true
        first.value: 0.3
        second.value: 0.7
    }
}
