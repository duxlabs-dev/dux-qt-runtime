import QtQuick
import QtQuick.Controls.Basic
Window {
    visible: true; width: 400; height: 400
    property var input: ["wait 50", "call show"]
    Item { id: other; objectName: "other"; x: 50; y: 60; width: 100; height: 100 }
    Item {
        id: host
        objectName: "host"
        x: 10; y: 10; width: 300; height: 300
        Menu {
            id: menu
            popupType: Popup.Item
            enter: null; exit: null
            width: 80
            MenuItem { height: 30 }
            MenuItem { id: second; height: 30 }
        }
    }
    function at(name, ...where) {
        menu.parent = host
        menu.x = 7
        menu.y = 8
        menu.popup(...where)
        console.log(name, menu.visible, menu.parent.objectName, menu.x, menu.y, menu.currentIndex)
        menu.close()
        menu.currentIndex = -1
    }
    function show() {
        at("point", Qt.point(30, 40))
        at("numbers", 31, 41)
        at("item and point", other, Qt.point(5, 6))
        at("item and numbers", other, 5, 5)
        at("null and numbers", null, 5, 5)
        at("point and entry", Qt.point(30, 60), second)
        at("numbers and entry", 30, 70, second)
        at("item, point and entry", other, Qt.point(5, 80), second)
        at("item, numbers and entry", other, 5, 90, second)
    }
}
