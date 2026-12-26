import QtQuick

Item {
    states: State { name: "known" }

    Component.onCompleted: {
        state = "unknown"
        console.log(state)
        state = "known"
        console.log(state)
        Qt.quit()
    }
}
