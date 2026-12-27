import QtQuick

Window {
    id: win
    visible: false
    FocusScope {
        id: scope
        Item { id: field }
    }
    Component.onCompleted: {
        field.forceActiveFocus()
        console.log(win.active, contentItem.focus, scope.focus, field.focus, field.activeFocus, activeFocusItem === null)
        Qt.quit()
    }
}
