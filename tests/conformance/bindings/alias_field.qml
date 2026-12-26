import QtQuick

Item {
    id: root
    property rect area: Qt.rect(1,2,3,4)
    property alias selected: root.area.x
    onSelectedChanged: console.log("selected", selected)

    Component.onCompleted: {
        area.y = 5
        selected = 6
        console.log(area)
        Qt.quit()
    }
}
