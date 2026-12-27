import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.Material as M
Item {
    id: top
    width: 400
    height: 400
    function say(what, items) {
        console.log(what, items.map(i => `${i.font.pixelSize} ${i.font.bold ? "bold" : "-"} ${i.font.italic ? "italic" : "-"}`).join(" | "))
    }
    Pane {
        id: outer
        font.pixelSize: 21
        Item {
            Button { id: plain; text: "a" }
            Label { id: label; text: "a" }
            Text { id: bare; text: "a"; font.pixelSize: 9 }
            TextField { id: field }
            TextArea { id: area }
            GroupBox {
                id: box
                font.bold: true
                CheckBox { id: check; font.italic: true }
                Label { id: deep; font.pixelSize: 30; Label { id: deeper } }
            }
        }
        M.Button { id: material; text: "a" }
        ComboBox { id: combo; model: ["a", "b"] }
        SpinBox { id: spin }
    }
    Pane { id: other; font.pixelSize: 33; font.italic: true }
    Popup { id: popup; parent: outer; Label { id: inPopup } }
    Popup { id: own; parent: outer; font.pixelSize: 17; Button { id: inOwn } }
    Component { id: made; Button {} }
    property var late
    property bool ready
    Connections { target: top.ready ? plain : null; function onFontChanged() { console.log("plain changed", plain.font.pixelSize, plain.font.bold) } }
    Connections { target: top.ready ? check : null; function onFontChanged() { console.log("check changed", check.font.pixelSize) } }
    Component.onCompleted: {
        ready = true
        const all = [plain, label, field, area, box, check, deep, deeper, material, combo, spin]
        say("start", all)
        console.log("text", bare.font.pixelSize)
        console.log("popups", popup.font.pixelSize === Qt.application.font.pixelSize, inPopup.font.pixelSize === popup.font.pixelSize)
        say("own", [own, inOwn])
        outer.font.pixelSize = 25
        say("resized", all)
        outer.font.bold = true
        say("bold", all)
        box.font.bold = false
        say("not in the box", all)
        plain.font.pixelSize = 11
        outer.font.pixelSize = 26
        say("own size", [plain, label])
        outer.font = Qt.font({ pixelSize: 40 })
        say("whole", all)
        plain.parent = other.contentItem
        say("moved", [plain])
        late = made.createObject(outer.contentItem)
        say("made", [late])
        late.parent = other.contentItem
        say("moved", [late])
        late.parent = null
        console.log("alone", late.font.pixelSize === top.late.font.pixelSize)
        Qt.quit()
    }
}
