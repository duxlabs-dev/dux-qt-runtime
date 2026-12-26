import QtQuick

// A view given an array equal to the one it has keeps its delegates.
Item {
    id: root
    width: 100
    height: 100
    property var rows: [{ n: 1, deep: [1, "a"] }, { n: 2 }]

    component Cell: Item {
        required property var modelData
        property string owner
        width: 10
        height: 10
        Component.onCompleted: console.log("made", owner, JSON.stringify(modelData))
        Component.onDestruction: console.log("gone", owner)
    }

    ListView {
        id: list; anchors.fill: parent; model: root.rows; delegate: Cell { owner: "list" }
        onModelChanged: console.log("list model")
    }
    GridView {
        id: grid; anchors.fill: parent; model: root.rows; delegate: Cell { owner: "grid" }
        onModelChanged: console.log("grid model")
    }
    PathView {
        id: path
        anchors.fill: parent
        model: root.rows
        delegate: Cell { owner: "path" }
        path: Path { PathLine { x: 50; y: 50 } }
        onModelChanged: console.log("path model")
    }
    Repeater {
        id: repeater; model: root.rows; delegate: Cell { owner: "repeater" }
        onModelChanged: console.log("repeater model")
    }

    function give(what, value) {
        console.log("==", what)
        rows = value
        list.forceLayout()
        grid.forceLayout()
    }

    Component.onCompleted: {
        give("equal", [{ n: 1, deep: [1, "a"] }, { n: 2 }])
        give("other", [{ n: 1, deep: [1, "b"] }, { n: 2 }])
        give("plain", ["a", 2, null])
        give("plain again", ["a", 2, null])
        give("functions", [() => 1])
        give("functions again", [() => 1])
        give("objects", [root])
        give("objects again", [root])
        Qt.callLater(Qt.quit)
    }
}
