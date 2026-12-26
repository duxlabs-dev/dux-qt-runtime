import QtQuick

Item {
    property string name: "owner"
    Component { id: piece; Item { property string captured: name } }
    Loader { id: holder; property string name: "loader"; sourceComponent: piece }

    Component.onCompleted: {
        console.log(holder.item.captured)
        Qt.quit()
    }
}
