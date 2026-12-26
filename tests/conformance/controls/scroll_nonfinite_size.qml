import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 100; height: 200
    property var input: ["press 10 10", "move 10 30", "release", "call report"]
    function report() { console.log(bar.size, bar.position.toFixed(5)) }
    ScrollBar { id: bar; width: 20; height: 200; size: NaN }
}
