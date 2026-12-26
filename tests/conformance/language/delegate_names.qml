import QtQuick
Item { id: root
  Item { id: v; objectName: "outer v" }
  Repeater { model: ListModel { ListElement { v: 5 } } Item { id: inner; objectName: "d" + v; required property int v; Component.onCompleted: console.log(objectName, v) } }
  Repeater { model: ListModel { ListElement { v: 5 } } Item { objectName: "d" + v; Component.onCompleted: console.log(objectName, v) } }
  Repeater { model: 1; Item { objectName: "d" + v; property int v: 3; Component.onCompleted: console.log(objectName, v) } }
  Component.onCompleted: { Qt.quit() } }
