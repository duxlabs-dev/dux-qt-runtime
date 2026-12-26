import QtQuick
Item {
    id: root
    property alias a: e.width
    Rectangle { border { id: e; width: 3 } }
    Component.onCompleted: { try { console.log(a); a = 4; console.log(e.width) } catch (e) { console.log(e) } Qt.quit() }
}
