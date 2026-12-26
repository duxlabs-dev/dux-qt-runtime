import QtQuick
Item {
    id: root
    component Late: Item {
        id: me
        property int n: 1
        signal ping
        function flush() { console.log("flush", n); }
        function again(a) { console.log("again", a, me === null, typeof me); }
        function plan() { Qt.callLater(flush); Qt.callLater(again, 5); Qt.callLater(() => console.log("arrow", me === null, typeof n)); Qt.callLater(me.ping); }
        onPing: console.log("ping")
    }
    Component { id: c; Late {} }
    property var held
    Component.onCompleted: {
        const a = c.createObject(root); a.plan();
        const b = c.createObject(root); b.plan(); b.destroy();
        const d = c.createObject(root); held = d.flush; d.destroy();
        t.start();
    }
    Timer { id: t; interval: 50; onTriggered: {
        console.log("now", typeof held);
        try { held(); console.log("quiet"); } catch (e) { console.log("threw", e); }
        Qt.quit();
    } }
}
