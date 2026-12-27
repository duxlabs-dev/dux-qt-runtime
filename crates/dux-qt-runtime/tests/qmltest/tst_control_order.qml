import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item {
    id: win
    width: 400; height: 300
    property string log
    function say(...a) { log += a.join(" ") + "; " }
    component Loud: ComboBox {
        onCurrentIndexChanged: win.say("index", currentIndex, currentText, currentValue, displayText, editText)
        onCurrentTextChanged: win.say("text", currentText, displayText)
        onCurrentValueChanged: win.say("value", currentValue)
        onDisplayTextChanged: win.say("display", displayText)
        onEditTextChanged: win.say("edit", editText)
        onCountChanged: win.say("count", count)
        onActivated: win.say("activated")
        onAccepted: win.say("accepted")
        onAcceptableInputChanged: win.say("acceptable", acceptableInput)
    }
    Loud { id: plain; model: ["a", "b", "c"] }
    Loud { id: edit; editable: true; model: ["a", "b", "c"]; y: 50 }
    Loud { id: shown; displayText: "x" + currentIndex; model: ["a", "b", "c"]; y: 100 }
    SpinBox { id: spin; editable: true; y: 150; value: 5; to: 70; from: -5; onValueChanged: win.say("value", value); onValueModified: win.say("modified"); onDisplayTextChanged: win.say("display", displayText) }
    TextInput { id: input; text: "ab"; onAccepted: win.say("accepted"); onEditingFinished: win.say("finished"); onTextChanged: win.say("text", cursorPosition); onCursorPositionChanged: win.say("cursor", text); onTextEdited: win.say("edited") }
    TextField { id: field; text: "ab"; onAccepted: win.say("accepted"); onEditingFinished: win.say("finished"); onTextChanged: win.say("text", cursorPosition); onCursorPositionChanged: win.say("cursor", text); onTextEdited: win.say("edited") }
    TextEdit { id: area; text: "ab"; onEditingFinished: win.say("finished"); onTextChanged: win.say("text", cursorPosition, length); onCursorPositionChanged: win.say("cursor", text) }
    TextArea { id: area2; text: "ab"; onEditingFinished: win.say("finished"); onTextChanged: win.say("text", cursorPosition, length); onCursorPositionChanged: win.say("cursor", text) }
    TestCase {
        name: "Order"; when: windowShown
        function take(w) { console.log(w, "|", win.log); win.log = "" }
        function test_combo_data() { return [{ tag: "plain", o: plain }, { tag: "edit", o: edit }, { tag: "shown", o: shown }] }
        function test_combo(r) {
            const o = r.o; win.log = ""
            o.currentIndex = 2; take("set")
            o.currentIndex = -1; take("none")
            o.incrementCurrentIndex(); take("increment")
            o.currentValue = "b"; take("by value")
            o.model = ["b", "d"]; take("model")
            o.forceActiveFocus(); keyClick(Qt.Key_Down); take("down")
            o.editText = "b"; take("edit text"); console.log(o.currentIndex)
            keyClick(Qt.Key_Return); take("return"); console.log(o.currentIndex, o.editText)
        }
        function test_edit() {
            edit.model = ["one", "two"]; edit.currentIndex = 0; edit.forceActiveFocus(); win.log = ""
            edit.selectAll(); keyClick("t"); take("t")
            keyClick("w"); take("w"); keyClick(Qt.Key_Return); take("return")
            console.log(edit.currentIndex, edit.contentItem.text, edit.contentItem.selectedText)
            edit.selectAll(); keyClick("z"); keyClick(Qt.Key_Return); take("z"); console.log(edit.currentIndex)
            plain.forceActiveFocus(); take("left"); console.log(edit.currentIndex, edit.editText)
        }
        function test_spin() {
            spin.forceActiveFocus(); win.log = ""
            const c = spin.contentItem
            c.selectAll(); keyClick("4"); take("4"); keyClick("2"); take("2"); console.log(spin.value, c.text, spin.displayText)
            keyClick(Qt.Key_Return); take("return"); console.log(spin.value, c.text)
            c.selectAll(); keyClick("9"); keyClick("9"); keyClick(Qt.Key_Return); take("99"); console.log(spin.value, c.text)
            c.selectAll(); keyClick("7"); plain.forceActiveFocus(); take("left"); console.log(spin.value, c.text, c.enabled, c.readOnly)
            spin.forceActiveFocus(); c.selectAll(); keyClick("8"); keyClick(Qt.Key_Up); take("up"); console.log(spin.value, c.text)
            c.selectAll(); keyClick("x"); console.log(c.text); keyClick(Qt.Key_Backspace); keyClick(Qt.Key_Return); take("empty"); console.log(spin.value, c.text)
            c.selectAll(); keyClick("-"); console.log(c.text); keyClick("3"); keyClick(Qt.Key_Return); take("-3"); console.log(spin.value, c.text)
            console.log(c.x, c.y, c.width, c.height, spin.width, spin.height, c.horizontalAlignment, spin.leftPadding, spin.rightPadding, spin.padding, spin.inputMethodHints)
        }
        function test_text_data() { return [{ tag: "input", o: input }, { tag: "field", o: field }, { tag: "edit", o: area }, { tag: "area", o: area2 }] }
        function test_text(r) {
            r.o.forceActiveFocus(); win.log = ""
            keyClick("x"); take("x"); keyClick(Qt.Key_Backspace); take("backspace"); keyClick(Qt.Key_Return); take("return")
            r.o.insert(1, "zz"); take("insert"); r.o.remove(0, 1); take("remove"); r.o.text = "q"; take("set");
        }
    }
}
