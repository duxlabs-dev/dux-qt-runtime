import QtQuick

Item {
    id: root
    default property alias content: inner.data
    property alias actions: inner.actions
    property alias direct: own.data
    property list<Item> plain
    actions: Item { objectName: "base" }
    direct: Item { objectName: "base" }
    plain: Item { objectName: "base" }
    property Item held: Inner { id: inner }
    Item { id: own }
}
