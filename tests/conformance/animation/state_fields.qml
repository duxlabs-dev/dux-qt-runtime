import QtQuick

Item {
    id: box
    property point pos: Qt.point(width / 2, 15)
    width: 40
    states: State {
        name: "go"
        PropertyChanges { box.pos.x: 80 }
    }
    transitions: Transition {
        NumberAnimation { property: "pos.x"; duration: 32 }
        onRunningChanged: {
            console.log("running", running, box.pos.x, box.pos.y)
            if (!running) Qt.callLater(() => {
                if (box.state === "go") {
                    box.width = 100
                    console.log("active", box.pos.x)
                    box.state = ""
                } else {
                    box.width = 120
                    console.log("base", box.pos.x)
                    Qt.quit()
                }
            })
        }
    }
    Component.onCompleted: state = "go"
}
