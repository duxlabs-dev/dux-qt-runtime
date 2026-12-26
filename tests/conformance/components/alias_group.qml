import QtQuick

Item {
    property alias border: surface.border
    property alias radius: surface.radius
    property alias color: surface.color
    property int thickness: 3
    border.width: thickness
    border.color: "blue"
    color: "red"
    radius: thickness * 2

    Rectangle { id: surface }

    Component.onCompleted: {
        console.log(surface.border.width, surface.border.color, surface.color, surface.radius)
        thickness = 5
        console.log(border.width, surface.radius)
        Qt.quit()
    }
}
