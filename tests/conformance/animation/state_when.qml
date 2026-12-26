import QtQuick

Item {
    id: box
    property bool a: false
    property bool b: false
    states: [
        State { name: "first"; when: box.a; PropertyChanges { target: box; x: 10 } },
        State { name: "second"; when: box.b; PropertyChanges { target: box; x: 20 } }
    ]

    Component.onCompleted: {
        b = true
        console.log(state, x)
        a = true
        console.log(state, x)
        a = false
        console.log(state, x)
        b = false
        console.log(JSON.stringify(state), x)
        Qt.quit()
    }
}
