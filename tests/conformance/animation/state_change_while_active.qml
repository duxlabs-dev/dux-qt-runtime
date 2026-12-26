import QtQuick

Item {
    id: box
    width: 12; x: width / 2; y: 3
    states: State {
        name: "active"
        PropertyChanges { target: box; x: 32 }
    }
    onStateChanged: console.log("state", JSON.stringify(state), x, y)

    Component.onCompleted: {
        console.log("initial", x, y, opacity)
        state = "active"
        x = 70
        console.log("active", x, y, opacity)
        state = ""
        console.log("restored", x, y, opacity)
        width = 40
        console.log("resize", x)
        Qt.quit()
    }
}
