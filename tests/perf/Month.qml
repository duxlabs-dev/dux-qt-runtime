import QtQuick

// A month of a calendar: much that stays as it is.
Grid {
    columns: 7
    Repeater {
        model: 42
        Rectangle {
            id: day
            required property int index
            width: 150
            height: 130
            color: index % 7 > 4 ? "#1d1b20" : "#141218"
            border { width: 1; color: "#49454f" }
            Text { x: 8; y: 6; color: "#e6e0e9"; font.pixelSize: 13; text: day.index % 31 + 1 }
            Repeater {
                model: 5
                Rectangle {
                    required property int index
                    x: 4
                    y: 26 + index * 20
                    width: 142
                    height: 18
                    radius: 6
                    color: Qt.hsla(((day.index + index) % 12) / 12, 0.4, 0.35, 1)
                    Text { x: 6; anchors.verticalCenter: parent.verticalCenter; color: "white"; font.pixelSize: 11; text: "Event " + index + " of day " + day.index }
                }
            }
        }
    }
}
