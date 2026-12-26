import QtQuick
import QtQuick.Controls
import QtQuick.Window

Window {
    id: win
    width: 200; height: 200; visible: true
    function name(i) { return i ? (i.objectName || "?") : "none"; }
    function say(what) { console.log(what, "active", name(activeFocusItem), "main", main.focus, main.activeFocus, "search", search.focus, search.activeFocus, "field", field.focus, field.activeFocus); }
    onActiveFocusItemChanged: console.log("  ->", name(activeFocusItem))
    FocusScope {
        id: main; objectName: "main"
        anchors.fill: parent
        focus: true
        Component.onCompleted: forceActiveFocus()
        Keys.onPressed: e => console.log("key in main")
    }
    Loader {
        id: loader
        active: false
        sourceComponent: Component { Window { objectName: "other"; width: 50; height: 50; TextInput { focus: true; objectName: "otherText" } } }
    }
    FocusScope {
        id: search; objectName: "search"
        property bool opened: false
        property Item back: null
        parent: Overlay.overlay
        anchors.fill: parent
        focus: false
        visible: opened
        enabled: opened
        TextInput { id: field; objectName: "field"; width: 50; height: 20 }
        function open() { back = Window.window.activeFocusItem; opened = true; field.forceActiveFocus(); }
        function close() { opened = false; const t = back; back = null; if (t) t.forceActiveFocus(); }
    }
    Timer {
        interval: 300; running: true
        onTriggered: {
            win.say("start");
            search.open(); win.say("open");
            search.close(); win.say("close");
            search.open(); win.say("open");
            loader.active = true; loader.item.visible = true; win.say("other shown");
            search.close(); win.say("close");
            second.start();
        }
    }
    Timer { id: second; interval: 400; onTriggered: { win.say("later"); loader.item.visible = false; third.start(); } }
    Timer { id: third; interval: 400; onTriggered: { win.say("hidden"); win.requestActivate(); Qt.callLater(() => {win.say("end"); Qt.quit();}); } }
}
