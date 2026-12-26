import QtQuick

Item {
    id: box
    PropertyAction { id: set; target: box; properties: "width,height"; value: 9 }

    Component.onCompleted: {
        set.start()
        console.log(width, height, set.running)
        Qt.quit()
    }
}
