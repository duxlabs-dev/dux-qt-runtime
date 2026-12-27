import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item {
    id: root
    width: 400; height: 300
    property string log
    function say(s) { log += s + "; " }
    MouseArea { anchors.fill: parent; onPressed: root.say("pressed behind"); onReleased: root.say("released behind"); onClicked: root.say("clicked behind") }
    Button { id: opener; text: "b"; onActiveFocusChanged: root.say("button focus " + activeFocus) }
    component P: Popup {
        x: 100; y: 100; width: 100; height: 80
        onAboutToHide: root.say("about to hide"); onClosed: root.say("closed"); onOpenedChanged: root.say("opened " + opened)
        onActiveFocusChanged: root.say("focus " + activeFocus)
    }
    Item { id: holder; x: 20; y: 80; width: 200; height: 150
        P { id: plain; objectName: "plain" }
        P { id: focused; objectName: "focused"; focus: true }
        P { id: modal; objectName: "modal"; modal: true; focus: true }
        P { id: never; objectName: "never"; focus: true; closePolicy: Popup.NoAutoClose }
        P { id: escapes; objectName: "escape"; focus: true; closePolicy: Popup.CloseOnEscape }
        P { id: parentOnly; objectName: "outside parent"; closePolicy: Popup.CloseOnPressOutsideParent }
        P { id: onRelease; objectName: "release"; closePolicy: Popup.CloseOnReleaseOutside }
        Dialog { id: dialog; objectName: "dialog"; x: 100; y: 100; width: 150; height: 100; modal: true; focus: true; standardButtons: Dialog.Ok
            onAccepted: root.say("accepted"); onRejected: root.say("rejected"); onClosed: root.say("closed " + result) }
    }
    TestCase {
        name: "PopupClose"
        when: windowShown
        readonly property var popups: [plain, focused, modal, never, escapes, parentOnly, onRelease, dialog]
        function each(what, act) {
            for (const p of popups) {
                opener.forceActiveFocus()
                p.open(); wait(20)
                root.log = ""
                act()
                console.log(what, p.objectName + ":", root.log, p.visible)
                p.close(); wait(20)
                console.log("  focus back", opener.activeFocus)
            }
        }
        function test_escape() { each("escape", () => keyClick(Qt.Key_Escape)) }
        function test_far() { each("far", () => { mousePress(root, 390, 290); root.say("|"); mouseRelease(root, 390, 290) }) }
        function test_on_parent() { each("on parent", () => { mousePress(root, 30, 90); root.say("|"); mouseRelease(root, 30, 90) }) }
        function test_touch() { each("touch", () => { const t = touchEvent(root); t.press(1, root, 390, 290).commit(); root.say("|"); t.release(1, root, 390, 290).commit() }) }
        function test_drag_out() { each("drag out", () => { mousePress(root, 150, 210); mouseMove(root, 390, 290); root.say("|"); mouseRelease(root, 390, 290) }) }
    }
}
