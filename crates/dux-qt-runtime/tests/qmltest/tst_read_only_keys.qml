import QtQuick
import QtTest
FocusScope {
    id: win
    width: 200; height: 100; focus: true
    property string log
    Keys.onPressed: e => { log += "UP " }
    TextInput { id: line; text: "abc"; readOnly: true }
    TextEdit { id: area; text: "abc"; readOnly: true }
    TestCase { name: "Fixed"; when: windowShown
        function test_k() {
            for (const o of [line, area]) { o.forceActiveFocus(); const r = []
                for (const k of ["b", " ", "Backspace", "Delete", "Return", "Left", "Home", "Tab", "Up"]) { win.log = ""; keyClick(k.length == 1 ? k : Qt["Key_" + k]); r.push(k + ":" + win.log) }
                for (const k of ["V", "X", "Z", "C", "A"]) { win.log = ""; keyClick(Qt["Key_" + k], Qt.ControlModifier); r.push("^" + k + ":" + win.log) }
                console.log(r.join(", ")) } } }
}
