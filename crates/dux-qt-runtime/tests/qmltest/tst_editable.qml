import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import QtTest
Item {
    id: win
    width: 400; height: 400
    property string log
    function say(...a) { log += a.join(" ") + "; " }
    component Loud: ComboBox {
        editable: true; width: 140; height: 40
        model: ["one", "two", "three", "Four"]
        onCurrentIndexChanged: win.say("index", currentIndex)
        onDisplayTextChanged: win.say("display", displayText)
        onEditTextChanged: win.say("edit", editText)
        onActivated: win.say("activated")
        onAccepted: win.say("accepted", currentIndex, editText)
        onAcceptableInputChanged: win.say("acceptable", acceptableInput)
        onPressedChanged: win.say("pressed", pressed)
        onDownChanged: win.say("down", down)
    }
    Item { id: other; focus: true }
    Component { id: combo; Loud { } }
    Component { id: numbers; Loud { model: ["1", "22", "31"]; validator: IntValidator { bottom: 1; top: 30 } } }
    Component { id: templ; T.ComboBox { width: 100; height: 30; editable: true; model: ["one", "two"]; delegate: Item { }
        contentItem: TextInput { text: parent.editText }
        onEditTextChanged: win.say("edit", editText); onCurrentIndexChanged: win.say("index", currentIndex); onAccepted: win.say("accepted") } }
    Component { id: spin; SpinBox { width: 140; height: 40; editable: true; value: 5; to: 500; stepSize: 5
        textFromValue: v => v + " px"; valueFromText: t => parseInt(t) * 2
        validator: RegularExpressionValidator { regularExpression: /[0-9]+( px)?/ }
        onValueChanged: win.say("value", value); onValueModified: win.say("modified"); onDisplayTextChanged: win.say("display", displayText) } }
    Component { id: dspin; DoubleSpinBox { width: 140; height: 40; editable: true; value: 5; to: 500
        onValueChanged: win.say("value", value); onValueModified: win.say("modified"); onDisplayTextChanged: win.say("display", displayText) } }
    TestCase {
        name: "Editable"; when: windowShown
        function take(w, o) { console.log(w, "|", win.log, "|", o ? [o.contentItem.text, o.contentItem.selectedText, o.contentItem.cursorPosition, o.contentItem.activeFocus] : ""); win.log = "" }
        function make(c, reason) { const o = createTemporaryObject(c, win); if (reason !== undefined) o.forceActiveFocus(reason); win.log = ""; return o }
        function test_combo_type() {
            const o = make(combo, Qt.TabFocusReason); take("focus", o)
            for (const k of "thx") { keyClick(k); take(k, o) }
            keyClick(Qt.Key_Backspace); take("backspace", o)
            keyClick(Qt.Key_Backspace); take("backspace", o)
            keyClick(Qt.Key_Return); take("return", o)
            o.selectAll(); keyClick("f"); take("f", o); keyClick(Qt.Key_Return); take("return", o)
            o.selectAll(); take("all", o); keyClick("z"); keyClick(Qt.Key_Return); take("z", o)
            o.selectAll(); keyClick("o"); take("o", o); other.forceActiveFocus(); take("left", o); console.log(o.currentIndex, o.editText)
        }
        function test_combo_left() {
            const o = make(combo, Qt.TabFocusReason)
            o.selectAll(); keyClick("q"); other.forceActiveFocus(); take("left", o); console.log(o.currentIndex, o.editText)
        }
        function test_combo_mouse() {
            const o = make(combo)
            mouseClick(o, 30, 20); take("click text", o); console.log(o.popup.visible)
            mouseClick(o, 130, 20); take("click arrow", o); console.log(o.popup.visible); o.popup.close(); tryCompare(o.popup, "visible", false)
            mouseMove(o, 30, 20); console.log(o.contentItem.hovered, o.hovered, o.contentItem.x, o.contentItem.width, o.indicator.x, o.indicator.width)
        }
        function test_numbers() {
            const o = make(numbers, Qt.TabFocusReason)
            o.selectAll(); keyClick("4"); take("4", o); keyClick("0"); take("0", o); keyClick(Qt.Key_Return); take("return", o)
            o.selectAll(); keyClick("2"); take("2", o); keyClick("a"); take("a", o); keyClick(Qt.Key_Return); take("return", o)
        }
        function test_templ() {
            const o = make(templ, Qt.TabFocusReason); take("focus", o)
            keyClick("x"); take("x", o); o.contentItem.selectAll(); keyClick("t"); take("t", o); keyClick(Qt.Key_Return); take("return", o)
        }
        function test_spins_data() { return [{ tag: "custom", c: spin }, { tag: "double", c: dspin }] }
        function test_spins(r) {
            const o = make(r.c, Qt.TabFocusReason); take("focus", o)
            const c = o.contentItem
            c.selectAll(); keyClick("4"); take("4", o); keyClick("1"); take("1", o); keyClick("."); keyClick("5"); take(".5", o); keyClick(Qt.Key_Return); take("return", o)
            c.selectAll(); keyClick("7"); mouseClick(o, 130, 20); take("step", o)
            c.selectAll(); keyClick("8"); other.forceActiveFocus(); take("left", o); console.log(o.value)
            o.editable = false; console.log(c.readOnly, c.enabled); o.forceActiveFocus(Qt.TabFocusReason); keyClick("3"); take("not editable", o)
            mouseClick(o, 60, 20); console.log(o.activeFocus, c.activeFocus)
        }
    }
}
