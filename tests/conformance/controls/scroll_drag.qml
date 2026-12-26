import QtQuick
import QtQuick.Templates as T

Window {
    visible: true; width: 300; height: 250
    property var input: ["press 10 55", "call report", "move 10 75", "call report", "release 10 75", "call report",
                         "press 10 125", "call report", "release 10 125", "call report", "call snap",
                         "press 10 20", "call report", "move 10 96", "call report", "release 10 96", "call report"]
    T.ScrollBar {
        id: bar; width: 20; height: 200
        size: 0.25; position: 0.25; stepSize: 0.2
    }
    function snap() { bar.snapMode = T.ScrollBar.SnapOnRelease }
    function report() { console.log(bar.pressed, bar.active, bar.position, bar.visualPosition) }
}
