import QtQuick
import QtQuick.Controls
import QtTest

Item {
    id: win
    width: 600
    height: 300
    Component { id: dialog; Dialog { title: "T"; header.objectName: "mine"; footer.objectName: "ours"; standardButtons: Dialog.Ok | Dialog.Cancel; Item { implicitWidth: 400; implicitHeight: 40 } } }
    Component { id: bare; Dialog { } }
    Component { id: box; DialogButtonBox { } }
    Component { id: chain; Column { DialogButtonBox { standardButtons: DialogButtonBox.Ok | DialogButtonBox.Cancel } RangeSlider { first.handle.objectName: "first"; second.handle.objectName: "second" } Button { text: "last" } } }
    Component { id: button; Button { } }
    Component { id: view; ScrollView { width: 80; height: 80; contentItem.objectName: "mine"; Item { implicitWidth: 40; implicitHeight: 300 } } }
    Component { id: fields; Column { TextField { placeholderText: "hint" } TextArea { placeholderText: "hint" } } }
    TestCase {
        name: "DialogParts"
        when: windowShown
        function test_dialog() {
            const o = createTemporaryObject(dialog, win), h = o.header, f = o.footer, c = o.contentItem
            const log = []
            for (const s of ["accepted", "rejected", "aboutToHide", "closed"]) o[s].connect(() => log.push(s + " " + o.result))
            o.open()
            tryCompare(o, "opened", true)
            const sizes = () => [h.visible, f.visible, h.y, f.y === o.height - f.height, h.width === o.width, f.width === o.width,
                                 c.x, c.y === (h.visible ? h.height : 0) + o.topPadding, c.height,
                                 o.height === (h.visible ? h.height : 0) + (f.visible ? f.height : 0) + o.topPadding + o.bottomPadding + 40,
                                 o.implicitHeaderHeight === (h.visible ? h.implicitHeight : 0), o.implicitFooterHeight === (f.visible ? f.implicitHeight : 0)]
            console.log(h.objectName, f.objectName, h.text, h.elide, h.padding, h.leftPadding, h.bottomPadding, h.font.bold, f.spacing, f.padding, f.topPadding, f.alignment, f.position, f.count)
            console.log(sizes())
            o.title = ""
            waitForRendering(win, 100)
            console.log(sizes())
            o.standardButtons = Dialog.NoButton
            waitForRendering(win, 100)
            console.log(sizes())
            console.log(o.standardButton(Dialog.Ok))
            o.standardButtons = Dialog.Ok | Dialog.Cancel
            waitForRendering(win, 100)
            o.standardButton(Dialog.Ok).clicked()
            tryCompare(o, "visible", false)
            o.open()
            tryCompare(o, "opened", true)
            mouseClick(o.standardButton(Dialog.Cancel))
            tryCompare(o, "visible", false)
            console.log(log.join("; "))
        }
        function test_bare() {
            const o = createTemporaryObject(bare, win)
            console.log(o.implicitWidth, o.implicitHeight, o.implicitHeaderHeight, o.implicitFooterHeight, o.header.visible, o.footer.visible)
        }
        function test_order() {
            const names = b => { const all = []; for (let i = 0; i < b.count; i++) all.push(b.itemAt(i).text + (b.itemAt(i).focus ? "*" : "")); return all.join() + " " + b.currentIndex }
            const all = [DialogButtonBox.Ok | DialogButtonBox.Cancel | DialogButtonBox.Help | DialogButtonBox.Yes | DialogButtonBox.No | DialogButtonBox.Discard | DialogButtonBox.Apply | DialogButtonBox.Reset,
                         DialogButtonBox.Cancel | DialogButtonBox.Help, DialogButtonBox.Close | DialogButtonBox.Save]
            const o = createTemporaryObject(box, win)
            console.log(o.buttonLayout)
            for (const layout of [0, 1, 2, 3, 4])
                for (const s of all) {
                    o.buttonLayout = layout
                    o.standardButtons = s
                    waitForRendering(win, 100)
                    console.log(layout, names(o))
                }
            const added = createTemporaryObject(box, win)
            for (const role of [-1, DialogButtonBox.RejectRole, DialogButtonBox.YesRole]) {
                const b = button.createObject(null, { text: "r" + role })
                b.DialogButtonBox.buttonRole = role
                added.addItem(b)
            }
            waitForRendering(win, 100)
            console.log(names(added))
        }
        function test_room() {
            const o = createTemporaryObject(box, win, { standardButtons: DialogButtonBox.Ok | DialogButtonBox.Cancel, width: 400, height: 100 })
            for (const a of [0, Qt.AlignLeft, Qt.AlignRight, Qt.AlignHCenter, Qt.AlignRight | Qt.AlignTop, Qt.AlignLeft | Qt.AlignBottom]) {
                o.alignment = a
                waitForRendering(win, 100)
                const l = o.contentItem, x = o.itemAt(0), y = o.itemAt(1), whole = x.width + y.width + o.spacing
                const at = l.x - o.leftPadding, down = l.y - o.topPadding
                console.log(a, whole === o.availableWidth, Math.round(at - (o.availableWidth - whole)) === 0, Math.round(at - (o.availableWidth - whole) / 2) === 0, at === 0,
                            down === 0, down === (o.availableHeight - x.height) / 2, down === o.availableHeight - x.height, x.x, y.x === x.width + o.spacing)
            }
        }
        function test_focus() {
            const o = createTemporaryObject(chain, win)
            const at = () => { const i = win.Window.activeFocusItem; return i.text || i.objectName }
            o.children[0].forceActiveFocus()
            let seen = [at()]
            for (const k of [Qt.Key_Tab, Qt.Key_Tab, Qt.Key_Tab, Qt.Key_Tab, Qt.Key_Tab, Qt.Key_Backtab, Qt.Key_Backtab, Qt.Key_Backtab, Qt.Key_Backtab, Qt.Key_Left, Qt.Key_Right, Qt.Key_Right]) {
                k === Qt.Key_Backtab ? keyClick(Qt.Key_Tab, Qt.ShiftModifier) : keyClick(k)
                seen.push(at() + " " + o.children[0].currentIndex)
            }
            console.log(seen.join(", "))
        }
        function test_placeholder() {
            const o = createTemporaryObject(fields, win)
            for (const f of o.children) {
                const hint = Array.from(f.children).find(c => c.text === "hint"), seen = []
                for (const align of [TextInput.AlignLeft, TextInput.AlignHCenter]) {
                    f.horizontalAlignment = align
                    for (const focus of [false, true]) { f.focus = focus; seen.push(hint.visible) }
                }
                console.log(seen.join(", "))
            }
        }
        function test_scroll_view() {
            const o = createTemporaryObject(view, win)
            console.log(o.contentItem.objectName, o.contentItem.width, o.contentItem.height, o.contentHeight, o.contentWidth)
        }
    }
}
