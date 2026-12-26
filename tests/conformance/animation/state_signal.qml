import QtQuick

Item {
    id: box
    signal ping(int value)
    onPing: value => console.log("base", value)
    states: State {
        name: "other"
        PropertyChanges { target: box; onPing: value => console.log("state", value) }
    }

    Component.onCompleted: {
        ping(1)
        state = "other"
        ping(2)
        state = ""
        ping(3)
        Qt.quit()
    }
}
