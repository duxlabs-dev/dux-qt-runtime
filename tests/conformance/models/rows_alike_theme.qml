import QtQuick
import "rows_alike"

// Rows whose bindings read the same but for what changes between two of them, and with no row made then.
Item {
    id: root
    property color accent: "steelblue"

    ListModel { id: rows }
    Repeater {
        id: view
        model: rows
        Rectangle {
            required property int index
            required property string name
            property color ink: Look.text
            property color line: Look.light ? root.accent : Look.text
            property real shade: Look.light ? 0.25 : 0.75
            color: root.accent
            border.color: ink
            opacity: shade
            onLineChanged: console.log(name, "line", line)
            Component.onCompleted: console.log(name, color, ink, line, border.color, opacity)
        }
    }
    function add(n, name) {
        for (let i = 0; i < n; i++)
            rows.append({ name: name + i })
    }
    Component.onCompleted: {
        add(6, "light")
        rows.clear()
        Look.light = false
        add(2, "dark")
        root.accent = "crimson"
        add(3, "red")
        Look.light = true
        add(2, "again")
        Qt.quit()
    }
}
