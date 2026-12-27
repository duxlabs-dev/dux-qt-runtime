import QtQuick
import QtQuick.Controls
import QtQuick.Templates as T
import QtTest

Item {
    id: win
    width: 300
    height: 300
    Component { id: few; ComboBox { model: ["a", "b", "c"]; currentIndex: 1 } }
    Component { id: many; ComboBox { model: 60; currentIndex: 30 } }
    Component { id: low; ComboBox { model: 5; currentIndex: 2; y: 250 } }
    Component { id: right; ComboBox { model: 5; x: 250 } }
    Component { id: empty; ComboBox { } }
    Component { id: styled; ComboBox { model: 3; popup.width: 200; popup.margins: 20 } }
    Component { id: bare; T.ComboBox { model: ["a", "b"]; currentIndex: 1; width: 50; height: 20 } }
    TestCase {
        name: "ComboPopup"
        when: windowShown
        function test_popup_data() {
            return [{ tag: "few", c: few }, { tag: "many", c: many }, { tag: "low", c: low }, { tag: "right", c: right },
                    { tag: "empty", c: empty }, { tag: "styled", c: styled }]
        }
        function test_popup(row) {
            const o = createTemporaryObject(row.c, win), p = o.popup, l = p.contentItem
            const row0 = () => l.itemAtIndex(Math.max(0, o.currentIndex))
            console.log("closed", p.width, p.topPadding, p.leftPadding, p.topMargin, p.implicitWidth, p.implicitHeight, p.closePolicy, p.modal, p.focus)
            p.open()
            tryCompare(p, "opened", true)
            waitForRendering(win, 100)
            const whole = l.contentHeight + p.topPadding + p.bottomPadding
            console.log("open", p.x, p.y === o.height, p.y === -p.height, p.y <= 20, p.width, p.height === Math.min(whole, win.height - 2 * p.topMargin))
            console.log("list", l.count, l.currentIndex, l.x, l.y, l.width, l.implicitHeight === l.contentHeight, l.clip, l.highlightMoveDuration, l.model === o.delegateModel)
            const d = row0()
            if (d) {
                console.log("row", d.width, d.text, d.highlighted, d.font.weight, d.hoverEnabled, l.contentHeight === d.height * l.count)
                console.log("scrolled", l.contentY === (l.contentHeight > l.height ? o.currentIndex * d.height : 0))
            }
            o.forceActiveFocus()
            for (const k of [Qt.Key_Down, Qt.Key_Down, Qt.Key_End]) {
                keyClick(k)
                console.log("highlighted", o.highlightedIndex, l.currentIndex, o.currentIndex)
            }
            tryVerify(() => l.contentHeight <= l.height || l.atYEnd)
            p.close()
            tryCompare(p, "visible", false)
            console.log("closed", o.highlightedIndex, l.currentIndex, l.count)
        }
        function test_without_delegate() {
            const o = createTemporaryObject(bare, win)
            console.log(o.count, o.currentIndex, o.currentText, o.displayText, o.popup, o.textAt(0), o.find("b"))
            o.incrementCurrentIndex()
            console.log(o.currentIndex)
            o.currentIndex = 0
            console.log(o.currentIndex, o.currentText)
        }
    }
}
