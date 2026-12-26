import QtQuick

Item {
    id: root
    width: 12
    x: width / 2
    states: [
        State { name: "a"; PropertyChanges { root.x: root.width + 3 } },
        State { name: "b"; PropertyChanges { root.x: 40; root.y: 15 } }
    ]
    onXChanged: console.log("x", x)
    Component.onCompleted: {
        state = "a"
        state = "b"
        width = 30
        state = ""
        console.log(x, y)
        width = 100
        console.log(x, y)
        Qt.quit()
    }
}
