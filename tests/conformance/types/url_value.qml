import QtQuick

Item {
    property url value: "https://example.org/a"
    property url other: "https://example.org/a"

    Component.onCompleted: {
        let next = Qt.url("https://example.org/a")
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.path = "/b" } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
