pragma Singleton
import QtQuick

// Outlives each page, like the app-wide preferences that delegates subscribe to.
QtObject {
    property int step: 0
    readonly property int density: step % 3
    readonly property int textSize: 13 + density
    readonly property int spacing: 6 + density
    readonly property color accent: step % 2 ? "#ad97ea" : "#b9dbe0"
    readonly property color ink: "#e4dff0"
    readonly property var labels: ["Notifications", "Display", "Keyboard", "Calendar", "Files"]

    function description(row) {
        const option = row.entry
        const title = labels[option.group]
        if (row.selected)
            return title + " / " + option.name
        const enabled = option.enabled && option.value > density
        return title + (enabled ? " · " + option.value + "%" : " · off")
    }
}
