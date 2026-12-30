import QtQuick
import QtQuick.Controls
Item {
    Action { id: save; text: "Save" }
    Menu {
        id: menu
        MenuItem { id: openItem; text: "Open" }
        MenuSeparator {}
        Action { id: closeAction; text: "Close" }
    }
    Component.onCompleted: {
        console.log(menu.count, menu.itemAt(0) === openItem, menu.actionAt(2) === closeAction)
        menu.addAction(save)
        console.log(menu.count, menu.itemAt(3).text, menu.actionAt(3) === save)
        menu.moveItem(3, 1)
        console.log(menu.actionAt(1) === save, menu.itemAt(3).text)
        menu.removeAction(save)
        console.log(menu.count, menu.actionAt(2) === closeAction)
        Qt.quit()
    }
}
