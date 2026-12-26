import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["click 10 10 right", "click 10 10", "click 10 10 ctrl", "click 60 10 shift", "click 60 10", "click 105 10", "click 95 10", "click 130 10"]
    Item { width: 50; height: 50
        TapHandler { acceptedButtons: Qt.RightButton; onTapped: (p, b) => console.log("right", b) }
        TapHandler { acceptedButtons: Qt.LeftButton; acceptedModifiers: Qt.NoModifier; onTapped: (p, b) => console.log("plain left", b) } }
    Item { x: 50; width: 40; height: 50
        TapHandler { acceptedModifiers: Qt.ShiftModifier; onTapped: console.log("shifted") } }
    Item { x: 110; width: 50; height: 50
        TapHandler { margin: 8; onTapped: p => console.log("margin", p.position) }
        TapHandler { enabled: false; onTapped: console.log("never") } }
}
