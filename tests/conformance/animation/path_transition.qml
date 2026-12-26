import QtQuick

Item {
    id: box
    x: 10; y: 30
    states: State {
        name: "go"
        PropertyChanges { box.x: 90; box.y: 50 }
    }
    transitions: Transition {
        PathAnimation {
            duration: 32
            target: box
            path: Path { PathQuad { controlX: 30; controlY: 70 } }
        }
        onRunningChanged: {
            console.log(running, box.x, box.y)
            if (!running) Qt.quit()
        }
    }
    Component.onCompleted: state = "go"
}
