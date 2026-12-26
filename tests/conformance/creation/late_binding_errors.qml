import QtQuick
import "late_binding_errors"

Item { id: root
    Component { id: c; Base { name: "in"; svc: Nothing2 } }
    Loader { id: l }
    Loader { id: l2; asynchronous: true; onLoaded: { console.log("async", item.svc === root) } }
    Component.onCompleted: {
        let o = c.createObject(root, { svc: root }); console.log(o.svc === root)
        o = Qt.createComponent("late_binding_errors/Out.qml").createObject(root, { svc: root }); console.log(o.svc === root)
        l.setSource("late_binding_errors/Out.qml", { svc: root }); console.log(l.item.svc === root)
        const i = Qt.createComponent("late_binding_errors/Out.qml").incubateObject(root, { svc: root }, Qt.Synchronous); console.log(i.status, i.object.svc === root)
        l2.setSource("late_binding_errors/Out.qml", { svc: root })
        const j = Qt.createComponent("late_binding_errors/Out.qml").incubateObject(root, { svc: root }); j.onStatusChanged = s => { console.log(s, j.object.svc === root); }
    }
    Timer { running: true; interval: 200; onTriggered: Qt.quit() }
}
