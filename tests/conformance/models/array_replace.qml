import QtQuick

Item {
    property var values: [1, 2]
    Repeater {
        id: rep
        model: values
        delegate: Item { property int n: modelData }
        onItemAdded: (i, obj) => console.log("added", i, obj.n)
        onItemRemoved: (i, obj) => console.log("removed", i, obj.n)
    }

    Component.onCompleted: {
        values.push(3)
        console.log(rep.count)
        values = values.slice()
        console.log(rep.count)
        Qt.quit()
    }
}
