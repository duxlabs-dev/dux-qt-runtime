// The animations of a Transition and a Behavior are made when they are first needed, without asking for required properties.
import QtQuick
Item {
    id: root
    component Needy: NumberAnimation {
        required property int level
        duration: 10
        Component.onCompleted: console.log("needy is complete")
    }
    property real moved: 0
    property real eased: 0
    Behavior on eased { Needy {} }
    states: State { name: "on"; PropertyChanges { target: root; moved: 5 } }
    transitions: Transition {
        id: transition
        onRunningChanged: {
            console.log("running", running);
            if (!running)
                finished.start();
        }
        NumberAnimation {
            property: "moved"
            duration: 10
            Component.onCompleted: console.log("sound is complete")
        }
        Needy { property: "moved" }
        NumberAnimation { required property int inline; property: "moved"; duration: 10 }
    }
    Timer {
        id: finished
        interval: 100
        onTriggered: {
            console.log(root.moved, root.eased, transition.animations.length);
            Qt.quit();
        }
    }
    Component.onCompleted: {
        eased = 4;
        state = "on";
        console.log("animations", transition.animations.length);
    }
}
