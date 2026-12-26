import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 60", "wait 30", "move 24 40", "wait 30", "move 24 20", "wait 30", "release 24 20", "wait 30"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        T.RangeSlider {
            id: r
            orientation: Qt.Vertical
            width: 40
            height: 100
            first.onMoved: console.log('first', first.value)
            second.onMoved: console.log('second', second.value)
            first.value: 0.3
            second.value: 0.6
        }
    }
}
