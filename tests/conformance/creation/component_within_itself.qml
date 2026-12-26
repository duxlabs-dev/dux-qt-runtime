import QtQuick

// A component whose object is still being made gives none to code.
Item {
    id: root
    property int made: 0

    Component {
        id: again
        Item {
            Component.onCompleted: {
                console.log("made", ++root.made)
                console.log("inner", again.createObject(root))
            }
        }
    }
    Component {
        id: outer
        Item {
            Component {
                id: inner
                Item { Component.onCompleted: console.log("outer again", outer.createObject(root)) }
            }
            Component.onCompleted: console.log("inner", inner.createObject(this) !== null)
        }
    }
    Component.onCompleted: {
        console.log(again.createObject(root) !== null, again.createObject(root) !== null)
        console.log(outer.createObject(root) !== null)
        Qt.quit()
    }
}
