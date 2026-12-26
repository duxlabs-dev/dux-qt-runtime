import QtQuick

Item {
    property string title: "owner"
    Component { id: make; Item { property string captured: title } }
    Item { id: host; property string title: "host" }

    Component.onCompleted: {
        let obj = make.createObject(host)
        console.log(obj.captured, obj.parent.title)
        Qt.quit()
    }
}
