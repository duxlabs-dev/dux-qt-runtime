import QtQuick
import "rows_alike"

Item {
    id: root
    property real zoom: 1

    ListModel { id: rows }
    Instantiator {
        id: view
        model: rows
        Item {
            id: row
            required property string name
            property int gap: Math.round(4 * Look.scale)
            property font title: Look.title
            width: Look.size * root.zoom
            height: child.height + gap * 2
            Item {
                id: child
                width: row.width - row.gap
                height: Math.max(row.width / 2, Look.size)
                scale: root.zoom
            }
            onHeightChanged: console.log(name, "height", height)
            Component.onCompleted: console.log(name, width, height, gap, child.width, child.height, child.scale, title.pixelSize)
        }
    }
    function add(n, name) {
        for (let i = 0; i < n; i++)
            rows.append({ name: name + i })
    }
    Component.onCompleted: {
        add(6, "one")
        rows.clear()
        Look.scale = 1.5
        add(2, "scaled")
        root.zoom = 2
        add(2, "zoomed")
        Look.scale = 1
        root.zoom = 1
        add(2, "back")
        Qt.quit()
    }
}
