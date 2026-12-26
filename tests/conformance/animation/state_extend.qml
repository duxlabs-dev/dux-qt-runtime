import QtQuick

Item {
    id: box
    states: [
        State { name: "a"; PropertyChanges { target: box; x: 4; y: 6 } },
        State { name: "b"; extend: "a"; PropertyChanges { target: box; y: 8 } }
    ]

    Component.onCompleted: {
        for (let s of ["b","a",""]) {
            state = s
            console.log(JSON.stringify(state), x, y)
        }
        Qt.quit()
    }
}
