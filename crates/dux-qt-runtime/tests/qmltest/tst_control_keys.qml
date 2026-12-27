import QtQuick
import QtQuick.Controls.Basic
import QtTest
FocusScope {
    id: win
    width: 400; height: 300
    property string log
    function say(...a) { log += a.join(" ") + "; " }
    focus: true
    Keys.onPressed: e => { win.say("up"); e.accepted = true }
    Keys.onReleased: e => { win.say("up"); e.accepted = true }
    Component { id: combo; ComboBox { model: ["ab", "bc", "bd", "Be"]; currentIndex: 1 } }
    Component { id: comboEditable; ComboBox { model: ["ab", "bc", "bd", "Be"]; currentIndex: 1; editable: true } }
    Component { id: comboWithoutPopup; ComboBox { model: 3; popup: null } }
    Component { id: spin; SpinBox { value: 5; to: 7 } }
    Component { id: spinEditable; SpinBox { value: 5; to: 70; editable: true } }
    Component { id: spinWrap; SpinBox { value: 7; to: 7; wrap: true } }
    Component { id: spinDouble; DoubleSpinBox { value: 5; to: 7 } }
    Component { id: slider; Slider { value: 0.5; stepSize: 0.1 } }
    Component { id: sliderVertical; Slider { value: 0.5; orientation: Qt.Vertical } }
    Component { id: dial; Dial { value: 0.5; stepSize: 0.1 } }
    Component { id: button; Button { text: "x"; checkable: true } }
    Component { id: delayButton; DelayButton { delay: 5000 } }
    Component { id: item; ItemDelegate { } }
    Component { id: menuItem; MenuItem { text: "m" } }
    Component { id: bar; ScrollBar { size: 0.2; height: 100; stepSize: 0.1; position: 0.4 } }
    Component { id: tumbler; Tumbler { model: 5; currentIndex: 2 } }
    Component { id: scroll; ScrollView { width: 50; height: 50; contentHeight: 300; Item { implicitHeight: 300; implicitWidth: 40 } } }
    Component { id: swipe; SwipeView { width: 50; height: 50; currentIndex: 1; Item {} Item {} Item {} } }
    Component { id: menuBar; MenuBar { Menu { title: "&File"; MenuItem { text: "One" } } } }
    TestCase {
        name: "ControlKeys"
        when: windowShown
        readonly property var watched: ["value", "position", "checked", "currentIndex", "down", "pressed", "editText", "highlightedIndex"]
        readonly property var heard: ["clicked", "activated", "toggled", "moved", "accepted", "valueModified", "highlighted", "triggered"]
        readonly property var keys: ["Up", "Down", "Left", "Right", "Home", "End", "PageUp", "Space", "Return", "Enter", "Escape", "Back", "Select", "B", "5", "Backspace"]
        function listen(o) {
            for (const w of watched)
                if (o[w] !== undefined && o[w + "Changed"] !== undefined && typeof o[w] !== "object")
                    o[w + "Changed"].connect(() => win.say(w, typeof o[w] === "number" ? Math.round(o[w] * 1000) / 1000 : o[w]))
            for (const h of heard)
                if (typeof o[h] === "function")
                    o[h].connect(a => win.say(h, typeof a === "object" ? "" : a))
            if (o.popup)
                o.popup.visibleChanged.connect(() => win.say("popup", o.popup.visible))
        }
        function type(o, key) {
            win.log = ""
            keyPress(Qt["Key_" + key])
            const pressed = win.log
            win.log = ""
            keyRelease(Qt["Key_" + key])
            console.log(key + ":", pressed, "|", win.log)
        }
        function test_closed_data() {
            const all = { combo, comboEditable, comboWithoutPopup, spin, spinEditable, spinWrap, spinDouble, slider, sliderVertical, dial, button, delayButton, item, menuItem, bar, tumbler, scroll, swipe, menuBar }
            return Object.entries(all).map(([tag, c]) => ({ tag, c }))
        }
        function test_closed(row) {
            for (const key of keys) {
                const o = createTemporaryObject(row.c, win)
                o.forceActiveFocus(Qt.TabFocusReason)
                listen(o)
                type(o, key)
                if (o.popup)
                    o.popup.close()
                o.destroy()
            }
        }
        function test_open_data() { return [{ tag: "combo", c: combo }, { tag: "comboEditable", c: comboEditable }] }
        function test_open(row) {
            for (const key of keys) {
                const o = createTemporaryObject(row.c, win)
                o.forceActiveFocus(Qt.TabFocusReason)
                o.popup.open()
                listen(o)
                type(o, key)
                o.popup.close()
                o.destroy()
            }
        }
    }
}
