import QtQuick

Window {
    width: 200
    height: 100
    visible: true
    property var input: ["call check"]
    Item { id: field }
    function check() {
        field.forceActiveFocus()
        console.log(field.activeFocus, field.activeFocusOnTab)
        field.activeFocusOnTab = false
        field.focusPolicy = Qt.ClickFocus
        console.log(field.activeFocusOnTab, field.focusPolicy)
    }
}
