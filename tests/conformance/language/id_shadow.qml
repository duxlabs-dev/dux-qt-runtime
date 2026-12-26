import QtQuick

Item {
    property string label: "root"
    Item {
        id: child
        property string label: "child"
        Item { id: leaf; property string found: label }
    }

    Component.onCompleted: {
        console.log(label, child.label, leaf.found)
        Qt.quit()
    }
}
