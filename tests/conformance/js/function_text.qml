import QtQuick
Item {
    id: root
    function t(a, b) { return 1 }
    property var v: function (x) { return x }
    property var w: x => x
    signal sig(int a)
    Timer { id: tm }
    Component.onCompleted: {
        function inner() {}
        const arrow = () => 1, o = { m() {}, p: function () {}, get g() { return 1 } }
        class K { static s() {} }
        for (const f of [t, root.t, v, w, inner, arrow, o.m, o.p, K, K.s, sig, root.sig, tm.start, Qt.rgba, Qt.callLater, console.log, vChanged, forceActiveFocus, "a".arg, Object.getOwnPropertyDescriptor(o, "g").get, Math.max, root.contains, Date, Number])
            console.log(JSON.stringify(f.name), f.length, String(f), f + "", typeof f.name)
        Qt.quit()
    }
}
