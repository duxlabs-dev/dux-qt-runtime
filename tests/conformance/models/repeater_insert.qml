import QtQuick

Item {
    ListModel {
        id: rows
        ListElement { title: "a" }
        ListElement { title: "b" }
        ListElement { title: "c" }
    }
    Repeater {
        id: view
        model: rows
        delegate: Item {
            required property int index
            required property string title
            onIndexChanged: console.log("index", title, index)
            onTitleChanged: console.log("title", title, index)
        }
        onItemAdded: (i, obj) => console.log("add", i, obj.title)
        onItemRemoved: (i, obj) => console.log("remove", i, obj.title)
    }

    Component.onCompleted: {
        console.log("edit")
        rows.insert(1,{title:"new"})
        for (let i=0; i<view.count; ++i) {
            let obj = view.itemAt(i)
            console.log(i, obj.index, obj.title)
        }
        Qt.quit()
    }
}
