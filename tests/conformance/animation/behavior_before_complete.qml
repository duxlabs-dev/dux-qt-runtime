import QtQuick

Item {
    id: root
    property int input: 1
    property real sample: input * 2
    Behavior on sample {
        id: b
        NumberAnimation {
            duration: 0
            Component.onCompleted: console.log("made")
        }
    }
    Repeater {
        model: 1
        Item { Component.onCompleted: root.input = 3 }
    }
    Component.onCompleted: {
        console.log(sample, b.targetValue, !!b.animation)
        input = 5
        console.log(sample, b.targetValue, !!b.animation)
        Qt.quit()
    }
}
