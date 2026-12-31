import QtQuick

// Where the second and third loop start without a `from`: an animation reads it anew only in the next loop of all that
// plays, not in that of a group in it or a Transition, and not if it ends in the frame of that loop or has its own loops.
Item {
    id: root

    property real bare: 5
    property real last: 5
    property real first: 5
    property real one: 5
    property real two: 5
    property real inner: 5
    property real group: 5
    property Item behavior: Item {
        Behavior on x {
            SequentialAnimation {
                loops: 3
                NumberAnimation { duration: 400 }
                PauseAnimation { duration: 400 }
            }
        }
    }
    property Item states: Item {
        states: State { name: "on"; PropertyChanges { root.states.x: 100 } }
        transitions: Transition {
            SequentialAnimation {
                loops: 3
                NumberAnimation { property: "x"; duration: 400 }
                PauseAnimation { duration: 400 }
            }
        }
    }

    NumberAnimation on bare { to: 100; duration: 800; loops: 3 }
    SequentialAnimation on last { loops: 3; PauseAnimation { duration: 400 } NumberAnimation { to: 100; duration: 400 } }
    SequentialAnimation on first { loops: 3; NumberAnimation { to: 100; duration: 400 } PauseAnimation { duration: 400 } }
    SequentialAnimation on one { loops: 3; NumberAnimation { to: 100; duration: 800 } }
    SequentialAnimation on two {
        loops: 3
        NumberAnimation { to: 60; duration: 400 }
        NumberAnimation { to: 100; duration: 400 }
    }
    SequentialAnimation on inner {
        NumberAnimation { to: 100; duration: 800; loops: 3 }
    }
    SequentialAnimation on group {
        SequentialAnimation {
            loops: 3
            NumberAnimation { to: 100; duration: 400 }
            PauseAnimation { duration: 400 }
        }
    }
    ParallelAnimation {
        running: true; loops: 3
        PauseAnimation { duration: 800 }
        NumberAnimation { target: root.other; property: "x"; to: 100; duration: 400 }
    }
    property Item other: Item {}
    property real own: 5
    property real ownInside: 5
    SequentialAnimation on ownInside {
        loops: 3
        SequentialAnimation { NumberAnimation { to: 100; duration: 150; loops: 2 } }
        PauseAnimation { duration: 500 }
    }
    property real inLoops: 5
    SequentialAnimation on inLoops {
        loops: 3
        SequentialAnimation {
            loops: 2
            ParallelAnimation { NumberAnimation { to: 100; duration: 150 } }
        }
        PauseAnimation { duration: 500 }
    }
    SequentialAnimation on own {
        loops: 3
        NumberAnimation { to: 100; duration: 150; loops: 2 }
        PauseAnimation { duration: 500 }
    }

    Timer {
        property int n
        interval: 200; repeat: true; running: true
        onTriggered: {
            const at = v => v === 100 ? "there" : v < 68 ? "low" : "high"
            if (++n % 2)
                console.log(n, at(root.bare), at(root.last), at(root.first), at(root.one), at(root.two), at(root.inner),
                    at(root.group), at(root.other.x), at(root.behavior.x), at(root.states.x),
                    at(root.own), at(root.ownInside), at(root.inLoops))
            if (n === 11)
                Qt.quit()
        }
    }
    Component.onCompleted: {
        behavior.x = 100
        states.state = "on"
    }
}
