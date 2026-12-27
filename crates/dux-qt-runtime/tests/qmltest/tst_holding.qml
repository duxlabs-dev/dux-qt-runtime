import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import QtTest
Item {
    id: win
    width: 400; height: 300
    property string log
    function say(...a) { log += a.join(" ") + "; " }
    component Loud: DelayButton {
        delay: 600
        width: 80; height: 30
        onPressedChanged: win.say("pressed", pressed)
        onDownChanged: win.say("down", down)
        onCheckedChanged: win.say("checked", checked)
        onToggled: win.say("toggled")
        onActivated: win.say("activated")
        onClicked: win.say("clicked")
        onReleased: win.say("released")
        onPressAndHold: win.say("held")
        onProgressChanged: if (progress === 0 || progress === 1) win.say("progress", progress)
    }
    Component { id: delay; Loud { } }
    Component { id: delayChecked; Loud { checked: true } }
    Component { id: tdelay; T.DelayButton {
        delay: 100; width: 80; height: 30
        onProgressChanged: win.say("progress", progress)
        onCheckedChanged: win.say("checked", checked)
        onActivated: win.say("activated")
        onClicked: win.say("clicked")
    } }
    Component { id: spin; SpinBox {
        value: 5; to: 7; width: 140; height: 40
        up.onPressedChanged: win.say("up", up.pressed)
        down.onPressedChanged: win.say("down", down.pressed)
        onValueModified: win.say("modified", value)
        onValueChanged: win.say("value", value)
    } }
    Component { id: combo; ComboBox {
        id: box
        width: 120; height: 40
        model: ["one", "two", "three"]
        onPressedChanged: win.say("pressed", pressed)
        onDownChanged: win.say("down", down)
        onActivated: i => win.say("activated", i)
        onHighlighted: i => win.say("highlighted", i)
        onHighlightedIndexChanged: win.say("highlightedIndex", highlightedIndex)
        onCurrentIndexChanged: win.say("currentIndex", currentIndex)
        delegate: ItemDelegate {
            required property int index
            required property string modelData
            width: 120; height: 30
            text: modelData
            highlighted: box.highlightedIndex === index
            onClicked: win.say("clicked", index)
        }
        popup: Popup {
            y: 40; width: 120; implicitHeight: 90; padding: 0
            onVisibleChanged: win.say("popup", visible)
            contentItem: ListView { implicitHeight: contentHeight; model: box.popup.visible ? box.delegateModel : null; currentIndex: box.highlightedIndex }
        }
    } }
    TestCase {
        name: "Hold"
        when: windowShown
        function take(what) { console.log(what, "|", win.log); win.log = "" }
        function test_delay_data() { return [{ tag: "off", c: delay }, { tag: "on", c: delayChecked }] }
        function test_delay(r) {
            const o = createTemporaryObject(r.c, win)
            mousePress(o); take("press")
            wait(100); take("half")
            wait(800); take("full")
            mouseRelease(o); take("release")
            wait(400); take("after")
            console.log(o.progress, o.checked)
            mousePress(o); take("press")
            wait(100); mouseRelease(o); take("early release"); wait(400); take("after")
            console.log(o.progress, o.checked)
            mousePress(o); wait(100); mouseMove(o, 200, 200); take("out"); wait(350); mouseRelease(o, 200, 200); take("release outside")
            wait(100); console.log(o.progress, o.checked)
            o.forceActiveFocus(); win.log = ""
            keyPress(Qt.Key_Space); wait(900); take("key held"); keyRelease(Qt.Key_Space); take("key up")
        }
        function test_tdelay() {
            const o = createTemporaryObject(tdelay, win)
            mousePress(o); take("press"); wait(150); take("later"); mouseRelease(o); take("release")
        }
        function test_spin_data() { return ["Up", "Down"].map(k => ({ tag: k, k })) }
        function test_spin(r) {
            const o = createTemporaryObject(spin, win)
            o.forceActiveFocus(); win.log = ""
            for (let i = 0; i < 3; i++) { keyPress(Qt["Key_" + r.k]); take("press"); keyRelease(Qt["Key_" + r.k]); take("release") }
            console.log(o.up.indicator.enabled, o.down.indicator.enabled)
        }
        function test_spin_mouse() {
            const o = createTemporaryObject(spin, win)
            mousePress(o, 130, 20); take("press"); mouseRelease(o, 130, 20); take("release")
            mousePress(o, 130, 20); take("press"); mouseMove(o, 70, 20); take("out"); mouseRelease(o, 70, 20); take("release")
            mousePress(o, 10, 20); take("press"); wait(450); console.log(o.value); mouseRelease(o, 10, 20); take("release after hold")
        }
        function test_combo_mouse() {
            const o = createTemporaryObject(combo, win)
            mousePress(o); take("press"); mouseRelease(o); take("release"); tryCompare(o.popup, "opened", true)
            mouseMove(o, 20, 95); wait(20); take("move")
            mousePress(o, 20, 95); take("press"); mouseRelease(o, 20, 95); take("release")
            tryCompare(o.popup, "visible", false); take("closed")
            mouseClick(o); take("click"); tryCompare(o.popup, "opened", true)
            mouseClick(o); take("click"); tryCompare(o.popup, "visible", false); take("closed")
            mousePress(o); mouseMove(o, 300, 200); take("moved out"); mouseRelease(o, 300, 200); take("release outside")
        }
    }
}
