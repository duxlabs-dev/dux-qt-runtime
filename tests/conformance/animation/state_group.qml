import QtQuick

Item {
    id: box
    StateGroup {
        id: group
        states: State { name: "on"; PropertyChanges { target: box; width: 15 } }
    }

    Component.onCompleted: {
        group.state = "on"
        console.log(JSON.stringify(state), group.state, width)
        group.state = ""
        console.log(width)
        Qt.quit()
    }
}
