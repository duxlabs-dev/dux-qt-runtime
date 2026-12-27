import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item {
    id: root
    width: 300; height: 200
    property string log
    function say(s) { log += s + "; " }
    component Area: MouseArea {
        onPressed: root.say("pressed"); onReleased: root.say("released " + containsMouse); onClicked: root.say("clicked"); onCanceled: root.say("canceled")
        onDoubleClicked: root.say("doubleClicked"); onPressAndHold: root.say("held"); onEntered: root.say("entered"); onExited: root.say("exited")
        onPressedChanged: root.say("pressed=" + pressed); onContainsMouseChanged: root.say("containsMouse=" + containsMouse); onPositionChanged: m => root.say("at " + m.x)
        onWheel: w => root.say("wheel " + w.angleDelta.y)
    }
    Area { id: area; width: 80; height: 80 }
    Area { id: hoverArea; x: 100; width: 80; height: 80; hoverEnabled: true }
    Rectangle { id: tapped; x: 200; width: 80; height: 80
        TapHandler { onPressedChanged: root.say("pressed=" + pressed); onTapped: root.say("tapped " + tapCount); onSingleTapped: root.say("single"); onDoubleTapped: root.say("double"); onCanceled: root.say("canceled") }
        HoverHandler { onHoveredChanged: root.say("hovered=" + hovered) }
    }
    Rectangle { id: dragged; y: 100; width: 80; height: 80
        DragHandler { target: null; onActiveChanged: root.say("active=" + active); onCanceled: root.say("canceled") }
        TapHandler { onPressedChanged: root.say("pressed=" + pressed); onTapped: root.say("tapped"); onCanceled: root.say("tap canceled") }
    }
    Button { id: button; x: 100; y: 100; width: 80; height: 80; text: "b"
        onPressed: root.say("pressed"); onReleased: root.say("released"); onClicked: root.say("clicked"); onCanceled: root.say("canceled"); onDoubleClicked: root.say("doubleClicked")
        onPressedChanged: root.say("pressed=" + pressed); onDownChanged: root.say("down=" + down); onActiveFocusChanged: root.say("focus=" + activeFocus) }
    TestCase {
        name: "PointerOrders"
        when: windowShown
        readonly property var all: [["area", area], ["hovered", hoverArea], ["tapped", tapped], ["dragged", dragged], ["button", button]]
        function each(what, act, some) {
            for (const [n, o] of some || all) {
                mouseMove(root, 299, 199); wait(20); root.forceActiveFocus()
                root.log = ""
                act(o)
                console.log(what, n + ":", root.log)
                wait(20)
            }
        }
        function test_click() { each("click", o => { mousePress(o, 40, 40); root.say("|"); mouseRelease(o, 40, 40) }) }
        function test_leave() { each("leave", o => { mousePress(o, 40, 40); mouseMove(o, 60, 40); root.say("|"); mouseMove(root, 299, 199); root.say("|"); mouseRelease(root, 299, 199) }) }
        function test_return() { each("return", o => { mousePress(o, 40, 40); mouseMove(root, 299, 199); mouseMove(o, 40, 40); root.say("|"); mouseRelease(o, 40, 40) }) }
        function test_touch() { each("touch", o => { const t = touchEvent(o); t.press(1, o, 40, 40).commit(); root.say("|"); t.release(1, o, 40, 40).commit() }) }
        function test_wheel() { each("wheel", o => mouseWheel(o, 40, 40, 0, 120)) }
        function test_hide() { each("hide", o => { mousePress(o, 40, 40); root.say("|"); o.visible = false; root.say("|"); mouseRelease(root, 299, 199); o.visible = true }, all.filter(a => a[1] !== hoverArea)) }
        function test_disable() { each("disable", o => { mousePress(o, 40, 40); root.say("|"); o.enabled = false; root.say("|"); mouseRelease(root, 299, 199); o.enabled = true }, all.filter(a => a[1] !== hoverArea)) }
    }
}
