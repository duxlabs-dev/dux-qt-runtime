import QtQuick

Item {
    id: root
    ScriptAction { id: action; script: console.log("script") }
    states: State {
        name: "test"
        StateChangeScript { id: sc; script: console.log("enter") }
        ParentChange { id: pc; target: root; x: 42 }
        AnchorChanges { id: ac; target: root }
    }
    Component.onCompleted: {
        for (let o of [action, sc, pc, ac]) {
            console.log(Object.keys(o).filter(k => ["script", "scriptName", "name", "target", "parent", "x", "y", "width", "height", "rotation", "scale", "anchors"].includes(k)).join(","))
        }
        console.log(typeof action.script, typeof pc.x, typeof ac.anchors)
        Qt.quit()
    }
}
