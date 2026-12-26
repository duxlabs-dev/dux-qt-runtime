import QtQuick
import QtQuick.Controls.Basic as Basic
import QtQuick.Controls.Fusion as Fusion
import QtQuick.Controls.Material as Material
import QtQuick.Templates as T
Item {
    Basic.SearchField { id: basic }
    Fusion.SearchField { id: fusion }
    Material.SearchField { id: material }
    T.SearchField { id: bare }
    T.SearchField { id: label; contentItem: Text {} }
    T.SearchField { id: own; contentItem: TextInput { text: own.text } }
    function show(what, field) {
        const line = field.contentItem
        console.log(" ", what, field.selectedText, field.selectionStart, field.selectionEnd, field.cursorPosition, "|",
            line?.selectedText, line?.selectionStart, line?.selectionEnd, line?.cursorPosition)
    }
    Component.onCompleted: {
        for (const [name, field] of Object.entries({basic, fusion, material, bare, label, own})) {
            console.log(name)
            field.text = "hello world"
            show("set", field)
            field.select(0, 5)
            show("select", field)
            field.deselect()
            show("deselect", field)
            field.select(2, 99)
            show("too far", field)
            field.cursorPosition = 3
            show("cursor", field)
            field.selectWord()
            show("word", field)
            field.selectAll()
            show("all", field)
            field.contentItem?.select?.(1, 3)
            show("by the line", field)
            field.text = "other"
            show("other text", field)
        }
        Qt.quit()
    }
}
