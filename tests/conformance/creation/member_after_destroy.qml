import QtQuick
Item {
    id: root
    component Late: Item {
        id: me
        property int n: 1
        signal ping
        function flush() { console.log("flush", typeof n, n); }
        function quiet() { console.log("quiet", me === null); }
        function plan(w) {
            console.log("plan", w);
            Qt.callLater(flush);
            Qt.callLater(quiet);
            Qt.callLater(() => console.log("arrow", w, me === null));
            Qt.callLater(() => { console.log(n) });
            Qt.callLater(me.forceActiveFocus);
        }
        Component.onDestruction: plan("ending")
    }
    Component { id: c; Late {} }
    Loader { id: l; sourceComponent: c }
    property var held: []
    Component.onCompleted: {
        l.active = false;
        const d = c.createObject(root);
        held = [d.flush, d.ping, d.forceActiveFocus, d.quiet, d.nChanged];
        d.destroy();
        t.start();
    }
    Timer { id: t; interval: 50; onTriggered: {
        console.log("now");
        for (const h of held) try { console.log(typeof h, h()); } catch (e) { console.log("threw", e); }
        Qt.quit();
    } }
}
