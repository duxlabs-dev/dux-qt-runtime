import QtQuick

Item {
    id: root
    property int n: 1
    property int m: 1
    Behavior on n {
        id: b
        NumberAnimation {
            duration: 0
            Component.onCompleted: console.log("made", b.targetValue, !!b.animation)
        }
    }
    Behavior on m {
        id: c
        NumberAnimation {
            id: named
            duration: 0
            Component.onCompleted: console.log("named")
        }
    }
    Component.onCompleted: {
        console.log("start", !!b.animation, named === c.animation)
        n = 1
        console.log("same", !!b.animation)
        n = 2
        console.log("changed", !!b.animation)
        Qt.quit()
    }
}
