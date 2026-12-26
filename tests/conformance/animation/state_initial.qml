import QtQuick

Item {
    id: root
    property bool hot: true
    states: State {
        when: root.hot
        PropertyChanges { root.x: 40 }
        onCompleted: console.log("complete", name, root.x)
    }
    transitions: Transition {
        NumberAnimation { property: "x"; duration: 100 }
        onRunningChanged: console.log("running", running)
    }
    Component.onCompleted: {
        console.log("initial", state, x)
        Qt.quit()
    }
}
