import QtQuick

Item {
    Item {
        id: box
        transform: [ Translate { x: 5; y: 8 }, Scale { xScale: 2; yScale: 3 } ]
    }

    Component.onCompleted: {
        console.log(box.mapToItem(this, 1,2), box.mapFromItem(this, 12,30))
        Qt.quit()
    }
}
