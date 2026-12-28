pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

// A month, each day with its entries.
GridLayout {
    id: grid
    property date now: new Date()
    readonly property var first: new Date(now.getFullYear(), now.getMonth(), 1)
    columns: 7
    rowSpacing: 0
    columnSpacing: 0
    Repeater {
        model: 42
        Rectangle {
            id: day
            required property int index
            readonly property var date: {
                const date = new Date(grid.first)
                date.setDate(1 - (date.getDay() + 6) % 7 + index)
                return date
            }
            readonly property var events: Entries.all.filter(e => e.time.getDay() === day.date.getDay()).slice(0, 3)
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: date.getMonth() === grid.first.getMonth() ? Colors.surface : Colors.raised
            border { width: 1; color: Colors.faded(Colors.ink, 0.1) }
            Text { x: 6; y: 4; text: day.date.getDate(); color: Colors.ink; font.pixelSize: 12 }
            Column {
                y: 24
                width: parent.width
                Repeater {
                    model: day.events
                    Rectangle {
                        required property var modelData
                        width: parent.width - 4
                        height: 18
                        radius: 5
                        color: Colors.accent
                        Text { anchors { fill: parent; leftMargin: 4 } text: Qt.formatTime(modelData.time, "h:mm ap") + " " + modelData.name; elide: Text.ElideRight; color: Colors.surface; font.pixelSize: 11 }
                    }
                }
            }
        }
    }
}
