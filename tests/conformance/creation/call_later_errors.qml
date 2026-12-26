import QtQuick
Item {
    id: root
    signal s1(int a)
    function bad() { console.log("bad"); undefinedName; }
    function bad2(a) { throw new Error("mine " + a); }
    function bad3() { throw "text"; }
    onS1: a => { console.log("s1", a); a.b.c; }
    Component.onCompleted: {
        Qt.callLater(bad); Qt.callLater(bad2, 3); Qt.callLater(bad3); Qt.callLater(s1, 4); Qt.callLater(() => { null.x });
        try { Qt.callLater(5); } catch (e) { console.log(e); }
        try { Qt.callLater(); } catch (e) { console.log(e); }
        t.start();
    }
    Timer { id: t; interval: 30; onTriggered: Qt.quit() }
}
