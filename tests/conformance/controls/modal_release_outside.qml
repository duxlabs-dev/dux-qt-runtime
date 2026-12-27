import QtQuick
import QtQuick.Controls.Basic

// A modal popup keeps a release outside of it from the window only when it kept the press.
ApplicationWindow {
    id: win
    width: 300; height: 300; visible: true
    property string log
    function say(...a) { log += a.join(" ") + "; " }
    Item {
        anchors.fill: parent
        DragHandler { id: drag; target: null; onActiveChanged: win.say("drag", active) }
        MouseArea {
            x: 200; y: 200; width: 60; height: 60
            onPressed: { win.say("area pressed"); if (win.opens) menu.open() }
            onReleased: win.say("area released"); onClicked: win.say("area clicked"); onCanceled: win.say("area canceled")
        }
        Rectangle { x: 200; y: 100; width: 60; height: 60
            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onPressedChanged: { win.say("tap", pressed); if (pressed && win.opens) menu.open() } onTapped: win.say("tapped") } }
    }
    property bool opens
    Popup {
        id: menu
        x: 20; y: 20; width: 100; height: 100; padding: 0; modal: true
        onClosed: win.say("closed")
        contentItem: Item {
            MouseArea { width: 100; height: 40; onPressed: win.say("inner pressed"); onReleased: win.say("inner released", containsMouse); onClicked: win.say("inner clicked"); onCanceled: win.say("inner canceled") }
            Item { y: 40; width: 100; height: 40; TapHandler { onPressedChanged: win.say("inner tap", pressed); onTapped: win.say("inner tapped") } }
        }
    }
    function begin(what, opening) { log = what + ": "; opens = opening; if (!opening) menu.open() }
    function show() { console.log(log + "drag", drag.active, "open", menu.opened); opens = false; menu.close() }
    function area() { begin("press in an area", false) }
    function handler() { begin("press in a handler", false) }
    function nothing() { begin("press in nothing", false) }
    function plain() { menu.modal = false; begin("in nothing of a plain one", false) }
    function again() { menu.modal = true }
    function outside() { begin("press outside", false) }
    function byArea() { begin("opened by an area", true) }
    function byTap() { begin("opened by a handler", true) }
    property list<string> input: [
        "call area", "wait 20", "press 60 40", "move 100 100", "move 160 160", "move 180 180", "release 180 180", "call show", "wait 20",
        "call handler", "wait 20", "press 60 80", "move 100 100", "move 160 160", "move 180 180", "release 180 180", "call show", "wait 20",
        "call nothing", "wait 20", "press 60 110", "move 100 130", "move 160 160", "move 180 180", "release 180 180", "call show", "wait 20",
        "call plain", "wait 20", "press 60 110", "move 100 130", "move 160 160", "move 180 180", "release 180 180", "call show", "wait 20", "call again",
        "call outside", "wait 20", "press 220 220", "move 230 230", "release 230 230", "call show", "wait 20",
        "call byArea", "press 220 220", "wait 20", "release 220 220", "call show", "wait 20",
        "call byTap", "press 220 120", "wait 20", "release 220 120", "call show", "wait 20"
    ]
}
