import QtQuick

// Labels that are let go are kept for the next sections, up to five.
Item {
    id: root
    width: 100
    height: 100

    ListModel {
        id: m
        ListElement { s: "s0"; n: 0 }
        ListElement { s: "s0"; n: 1 }
        ListElement { s: "s0"; n: 2 }
        ListElement { s: "s1"; n: 3 }
        ListElement { s: "s1"; n: 4 }
        ListElement { s: "s1"; n: 5 }
        ListElement { s: "s2"; n: 6 }
        ListElement { s: "s2"; n: 7 }
        ListElement { s: "s2"; n: 8 }
        ListElement { s: "s3"; n: 9 }
        ListElement { s: "s3"; n: 10 }
        ListElement { s: "s3"; n: 11 }
        ListElement { s: "s4"; n: 12 }
        ListElement { s: "s4"; n: 13 }
        ListElement { s: "s4"; n: 14 }
        ListElement { s: "s5"; n: 15 }
        ListElement { s: "s5"; n: 16 }
        ListElement { s: "s5"; n: 17 }
        ListElement { s: "s6"; n: 18 }
        ListElement { s: "s6"; n: 19 }
    }

    ListView {
        id: v
        width: 100
        height: 60
        model: m
        cacheBuffer: 0
        section.property: "s"
        section.delegate: Item {
            required property string section
            width: 100
            height: 10
            Component.onCompleted: console.log("made", section)
            Component.onDestruction: console.log("gone", section)
            onSectionChanged: console.log("now", section)
        }
        delegate: Item { width: 100; height: 10 }
    }

    Timer {
        property int at: 0
        interval: 30
        repeat: true
        running: true
        onTriggered: {
            let steps = [
                () => v.contentY = 50, () => v.contentY = 120, () => v.contentY = 0, () => m.remove(0, 3),
                () => m.insert(0, { s: "z", n: 50 }), () => v.positionViewAtEnd(),
                () => Qt.quit()]
            console.log("step", at)
            steps[at++]()
            v.forceLayout()
        }
    }
}
