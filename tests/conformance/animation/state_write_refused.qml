import QtQuick

Item {
    id: root

    property int v: 0
    property int w: 0
    property string from: ""
    property bool on: false

    function write(where) {
        if (from !== where)
            return
        group.state = "a"
        console.log("same name", group.state)
        group.state = "b"
        console.log("written from", where, group.state)
    }
    function enter(where) {
        from = where
        group.state = "a"
        console.log("entered", group.state, v, w)
        from = ""
        group.state = ""
        console.log("left", v, w)
    }

    onVChanged: write("a property")

    StateGroup {
        id: group
        onStateChanged: {
            console.log("state", state, root.v, root.w)
            root.write("the state")
        }
        states: [
            State {
                name: "a"
                PropertyChanges { root.v: 1 }
                StateChangeScript { script: root.write("a script") }
            },
            State {
                name: "b"
                PropertyChanges { root.w: 1 }
            },
            State {
                name: "c"
                when: root.on
                PropertyChanges { root.w: 2 }
            },
            State {
                name: "d"
                StateChangeScript { script: root.on = true }
            }
        ]
    }

    Component.onCompleted: {
        enter("a property")
        enter("a script")
        enter("the state")
        group.state = "d"
        console.log("by when", group.state, w)
        group.state = "b"
        console.log("after", group.state, v, w)
        Qt.quit()
    }
}
