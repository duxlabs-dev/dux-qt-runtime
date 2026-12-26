import QtQuick
import QtQuick.Controls.Basic

// A press outside goes past every open popup in turn, to the first that holds it back.
Window {
    visible: true; width: 200; height: 200
    property var input: ["call a", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30",
        "call b", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30",
        "call c", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30",
        "call d", "wait 30", "press 110 110", "wait 10", "release 110 110", "wait 30", "wheel 20 20 0 -120", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30",
        "call e", "wait 30", "press 110 110", "wait 10", "release 110 110", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30",
        "call f", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30", "press 20 20", "wait 10", "release 20 20", "wait 30",
        "call g", "wait 50", "call shut", "wait 20", "press 20 20", "wait 10", "release 20 20", "wait 200", "press 20 20", "wait 10", "release 20 20", "wait 30"]
    component P: Popup {
        property string name
        width: 60; height: 60; enter: null; exit: null
        onOpenedChanged: console.log(name, opened)
        onAboutToShow: console.log(name, "shows")
        onVisibleChanged: console.log(name, "visible", visible)
    }
    function start(what) { one.close(); two.close(); three.close(); console.log("--", what) }
    function a() { start("two that close"); one.modal = two.modal = false; one.open(); two.open() }
    function b() { start("a tip over a modal one"); one.modal = true; one.open(); three.open() }
    function c() { start("a tip over one that closes"); one.modal = false; one.open(); three.open() }
    function d() { start("one that closes over a modal one"); one.modal = true; one.open(); two.open() }
    function e() { start("a modal one over one that closes"); one.modal = false; two.modal = true; one.open(); two.open() }
    function f() { start("both, pressed outside both"); one.modal = true; two.modal = false; one.open(); two.open() }

    function g() { start("while a modal one goes"); slow.open() }
    function shut() { slow.close() }

    MouseArea { anchors.fill: parent; onPressed: console.log("behind"); onWheel: console.log("wheel behind") }
    P { id: slow; name: "slow"; x: 80; y: 80; modal: true; exit: Transition { PauseAnimation { duration: 150 } } }
    P { id: one; name: "one"; x: 80; y: 80; onAboutToHide: console.log("one hides") }
    P { id: two; name: "two"; x: 120; y: 120; onAboutToHide: console.log("two hides") }
    P { id: three; name: "tip"; x: 120; y: 120; closePolicy: Popup.NoAutoClose }
}
