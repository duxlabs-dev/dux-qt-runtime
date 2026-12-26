import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["touch press 0 10 10", "touch move 0 20 10", "touch press 1 30 30", "touch release 1 30 30", "touch release 0 20 10", "touch press 0 110 10", "touch release 0 110 10"]
    MouseArea { width: 100; height: 100
        onPressed: m => console.log("pressed", m.x, m.button, m.buttons, m.source)
        onPositionChanged: m => console.log("position", m.x)
        onReleased: m => console.log("released", m.x)
        onClicked: console.log("clicked"); onCanceled: console.log("canceled") }
    Item { x: 100; width: 100; height: 100; TapHandler { onTapped: (p, b) => console.log("tapped", p.position, b) } }
}
