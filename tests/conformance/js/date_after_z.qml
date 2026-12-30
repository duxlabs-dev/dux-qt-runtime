// Nothing can follow the Z of a date's text, but the formatters don't mind.
import QtQml
QtObject {
    id: root
    property date day
    function read(text) {
        try { root.day = text } catch (e) { return String(e) }
        return isNaN(root.day) ? "invalid" : root.day.toISOString()
    }
    Component.onCompleted: {
        for (const text of ["2024-02-01T00:00Z", "2024-02-01T00:00z", "2024-02-01T00:00Z05", "2024-02-01T00:00Z05:30"]) {
            console.log(text, read(text))
            console.log(" ", Qt.formatDateTime(text, "yyyy-MM-dd HH:mm"))
        }
        Qt.quit()
    }
}
