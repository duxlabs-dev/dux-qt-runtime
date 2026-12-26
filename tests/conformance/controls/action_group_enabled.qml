import QtQuick
import QtQuick.Controls.Basic
Item {
    ActionGroup {
        id: group
        onTriggered: action => console.log("group triggered", action === on)
        Action { id: off; enabled: false; onTriggered: console.log("off triggered") }
        Action { id: on; onTriggered: console.log("on triggered") }
        Action { id: bound; enabled: root.allowed }
    }
    ActionGroup { id: disabled; enabled: false }
    Action { id: single }
    Button { id: button; action: on }
    QtObject { id: root; property bool allowed: true }
    function show(what) { console.log(what, off.enabled, on.enabled, bound.enabled, button.enabled) }
    Component.onCompleted: {
        show("start")
        group.enabled = false
        show("group off")
        on.trigger()
        group.enabled = true
        show("group on")
        off.trigger()
        on.trigger()
        group.enabled = false
        on.enabled = false
        off.enabled = true
        root.allowed = false
        show("set while off")
        group.enabled = true
        show("group on")
        root.allowed = true
        on.enabled = true
        show("set while on")
        group.enabled = false
        on.enabled = undefined
        show("reset while off")
        group.removeAction(on)
        console.log("left", on.enabled)
        disabled.addAction(single)
        console.log("joined", single.enabled)
        single.enabled = false
        disabled.removeAction(single)
        console.log("left", single.enabled)
        Qt.quit()
    }
}
