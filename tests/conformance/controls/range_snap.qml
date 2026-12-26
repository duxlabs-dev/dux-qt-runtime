import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 30 20", "wait 30", "move 40 24", "wait 30", "move 62 24", "wait 30", "release 62 24", "wait 30"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        T.RangeSlider {
            id: r
            width: 100
            height: 40
            first.handle: Item {
                x: r.first.visualPosition * 80
                width: 20
                height: 20
            }
            second.handle: Item {
                x: r.second.visualPosition * 80
                width: 20
                height: 20
            }
            first.onMoved: console.log("first", first.value)
            second.onMoved: console.log("second", second.value)
            first.onPressedChanged: console.log("first is", first.pressed)
            second.onPressedChanged: console.log("second is", second.pressed)
            first.value: 0.2
            second.value: 0.8
            stepSize: 0.25
            snapMode: T.RangeSlider.SnapAlways
        }
    }
}
