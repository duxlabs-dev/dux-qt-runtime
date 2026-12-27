import QtQuick
Item {
    width: 740
    height: 620
    Loader {
        anchors.fill: parent
        sourceComponent: Item {
            id: root
            readonly property string activePath: parent ? "home" : ""
            readonly property var ancestors: activePath.split("/")
            readonly property int depth: ancestors.length
            readonly property real activeEnd: depth * 168
            readonly property real trailingWidth: slotEnd - activeEnd
            property real slotEnd: 0
            onActivePathChanged: {
                console.log("path", activePath)
                slotEnd = 528
            }
            Flickable {
                anchors.fill: parent
                Item {
                    width: root.trailingWidth
                    onWidthChanged: console.log("width", width)
                }
            }
        }
        onLoaded: { console.log(item.trailingWidth); Qt.quit() }
    }
}
