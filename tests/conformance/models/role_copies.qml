import QtQuick

Item {
    ListModel {
        id: entries
        ListElement { title: "A"; bytes: 10; dir: true; kind: "folder" }
        ListElement { title: "B"; bytes: 20; dir: false; kind: "text" }
    }
    Repeater {
        id: rows
        model: entries
        delegate: Item {
            required property int index
            required property string title
            required property bool dir
            required property string kind
            required property int bytes
            property int edits: 0
            function show() { console.log(index, title, bytes, kind, dir, edits) }
        }
    }
    Component.onCompleted: {
        const b = rows.itemAt(1)
        b.title = "local"
        b.edits++
        entries.set(1, {title:"new", bytes:40})
        entries.move(1, 0, 1)
        rows.itemAt(0).show()
        rows.itemAt(1).show()
        entries.remove(0)
        entries.insert(0, {title:"other", bytes:8, kind:"pdf", dir:false})
        rows.itemAt(0).show()
        rows.itemAt(1).show()
        Qt.quit()
    }
}
