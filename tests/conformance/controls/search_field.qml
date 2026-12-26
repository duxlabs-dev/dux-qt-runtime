import QtQuick
import QtQuick.Controls.Basic
Item {
    SearchField {id:s;suggestionModel:["one","two","three"]}
    Component.onCompleted: {
        console.log(s.suggestionCount,s.currentIndex,s.highlightedIndex,s.live,s.placeholderText,s.selectTextByMouse,s.selectedText,s.cursorPosition)
        s.text="hello world";s.select(0,5)
        console.log(s.selectedText,s.selectionStart,s.selectionEnd,s.cursorPosition)
        s.deselect()
        console.log(s.selectedText,s.selectionStart,s.selectionEnd,s.cursorPosition)
        Qt.quit()
    }
}
