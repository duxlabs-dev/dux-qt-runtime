import QtQuick
import QtTest
Item {
    id: root
    width: 200; height: 200
    property string seen
    function k(what, e) { seen += what + "(" + [e.key.toString(16), JSON.stringify(e.text), e.modifiers.toString(16), e.isAutoRepeat].join(" ") + ") " }
    Item { id: a; focus: true; Keys.onPressed: e => root.k("press", e); Keys.onReleased: e => root.k("release", e); Keys.onShortcutOverride: e => root.k("override", e) }
    TextInput { id: input; y: 50; width: 100; height: 20 }
    Shortcut { sequence: "Ctrl+K"; onActivated: root.seen += "shortcut " }
    Timer { id: timer; interval: 0; onTriggered: root.seen += "timer " }
    TestCase {
        name: "Keys"; when: windowShown
        function init() { root.seen = "" }
        function show() { console.log(root.seen); root.seen = "" }
        function test_a_click() { keyClick(Qt.Key_A); show(); keyClick("a"); show(); keyClick("A"); show(); keyClick(Qt.Key_A, Qt.ShiftModifier); show(); keyClick(Qt.Key_Return); keyClick(Qt.Key_Escape); keyClick(Qt.Key_Left); keyClick(Qt.Key_Space); show() }
        function test_b_mods() { keyClick(Qt.Key_S, Qt.ControlModifier | Qt.ShiftModifier); show(); keyPress(Qt.Key_Shift); keyRelease(Qt.Key_Shift); show(); keyPress("b", Qt.AltModifier); show(); keyRelease("b", Qt.AltModifier); show() }
        function test_c_sequence() { keySequence("Ctrl+K"); show(); keySequence("Ctrl+K, Ctrl+C"); show(); keySequence(StandardKey.Copy); show();  }
        function test_d_char() { keyClick("+"); keyClick(" "); keyClick("~"); keyClick("\t"); show() }
        function test_f_type() { input.forceActiveFocus(); keyClick("h"); keyClick("I"); keyClick(Qt.Key_X); keyClick(Qt.Key_Y, Qt.ShiftModifier); console.log(input.text); a.forceActiveFocus() }
        function test_g_later() { Qt.callLater(() => root.seen += "later "); timer.start(); keyPress(Qt.Key_B); root.seen += "| "; keyRelease(Qt.Key_B); show() }
        function test_h_num() { keyClick(Qt.Key_5, Qt.KeypadModifier); keyClick(Qt.Key_F5); keyClick(Qt.Key_Backspace); keyClick(Qt.Key_Delete); show() }
        function test_i_tab() { keyClick(Qt.Key_Tab); console.log(input.activeFocus); show(); a.forceActiveFocus() }
    }
}
