import QtQuick
import QtQuick.Layouts

// A stack keeps the implicit size that a program gives it when it turns to another page.
Window {
    id: w
    width: 300; height: 300; visible: true
    component Box: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    StackLayout { id: written; Box {} Box {} Box { implicitWidth: 40 } }
    RowLayout { StackLayout { id: inner; Box {} Box {} } }
    StackLayout { id: bound; implicitHeight: children[currentIndex]?.implicitHeight ?? 0; Box {} Box { implicitHeight: 30 } Box { implicitHeight: 60 } }
    readonly property var stacks: [written, inner, bound]
    function say(t) { console.log(t, stacks.map(s => [s.width, s.height, s.implicitWidth, s.implicitHeight]).join(" | ")) }
    function turn(n) { for (const s of stacks) s.currentIndex = n }
    property var steps: [
        ["made", () => {}],
        ["written", () => { for (const s of [written, inner]) { s.implicitHeight = 3; s.implicitWidth = 7 } }],
        ["page 1", () => turn(1)],
        ["page 0", () => turn(0)],
        ["shown by hand", () => { for (const s of stacks) s.children[1].visible = true }],
        ["page 1 with it", () => turn(1)],
        ["page grows", () => { for (const s of stacks) s.children[1].implicitHeight = 80 }],
        ["page 0 again", () => turn(0)],
    ]
    Timer {
        interval: 80; running: true; repeat: true
        onTriggered: { const s = w.steps.shift(); if (!s) return Qt.quit(); s[1](); w.say(s[0]); later.start() }
    }
    Timer { id: later; interval: 40; onTriggered: w.say("  later") }
}
