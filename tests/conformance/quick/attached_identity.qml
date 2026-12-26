import QtQuick

Item {
    id: root
    Item { id: other }
    property var saved: root.Keys
    Component.onCompleted: {
        console.log(root.Keys === root.Keys, root.Keys === saved, root.Keys === other.Keys)
        console.log(other.Keys === other.Keys, root.Keys === root.KeyNavigation)
        console.log(root.LayoutMirroring === root.LayoutMirroring, root.LayoutMirroring === other.LayoutMirroring)
        console.log(Keys === root.Keys, Keys === other.Keys, Item === Item)
        Qt.quit()
    }
}
