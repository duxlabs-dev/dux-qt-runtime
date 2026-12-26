import QtQuick

Item {
    id: box
    width: 40
    x: width / 2
    states: State {
        name: "on"
        PropertyChanges { box.x: box.width + 2 }
        onCompleted: console.log("complete", box.x)
    }
    transitions: Transition {
        reversible: true
        to: "on"
        NumberAnimation { property: "x"; duration: 32 }
        onRunningChanged: {
            console.log("running", running, box.x)
            if (!running) Qt.callLater(() => {
                if (box.state === "on") {
                    box.width = 60
                    console.log("changed", box.x)
                    box.state = ""
                } else {
                    box.width = 90
                    console.log("base", box.x)
                    Qt.quit()
                }
            })
        }
    }
    Component.onCompleted: state = "on"
}
