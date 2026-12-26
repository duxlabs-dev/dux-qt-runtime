import QtQuick

Item {
    id: box
    width: 12; x: width / 2; y: 3
    states: State {
        name: "active"
        PropertyChanges { target: box; explicit: true; x: width + 4 }
    }
    onStateChanged: console.log("state", JSON.stringify(state), x, y)

    Component.onCompleted: {
        console.log("initial", x, y, opacity)
        state = "active"
        width = 60
        console.log("active", x, y, opacity)
        state = ""
        console.log("restored", x, y, opacity)
        width = 40
        console.log("resize", x)
        Qt.quit()
    }
}
