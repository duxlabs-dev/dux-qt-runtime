import QtQuick
Item {
    id: root
    property real length: { console.log("length"); return 4 }
    property real end: { console.log("end"); return length }
    property real remainder: { console.log("remainder"); return gap - end }
    property real gap: 0
    onLengthChanged: { console.log("changed"); gap = 15 }
    Item {
        width: { console.log("width"); return root.remainder }
        property real local: { console.log("local"); return 1 }
    }
    Component.onCompleted: { console.log(remainder); Qt.quit() }
}
