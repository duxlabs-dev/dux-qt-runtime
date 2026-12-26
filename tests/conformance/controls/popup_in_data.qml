import QtQuick
import QtQuick.Controls

// To QML a popup is one of the resources of the item it is declared in, not a child.
Item {
    id: root
    width: 100
    height: 100

    component Mine: Popup {}

    function names(list) {
        return Array.from(list).map(o => o.objectName).join()
    }

    Rectangle { objectName: "rectangle" }
    Mine { objectName: "mine" }
    Popup { objectName: "popup"; visible: true }
    QtObject { objectName: "object" }
    Menu { objectName: "menu" }

    Component.onCompleted: {
        console.log(names(data), "/", names(resources), "/", names(children))
        console.log(data.find(o => o instanceof Mine).objectName)
        Qt.quit()
    }
}
