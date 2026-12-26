import QtQuick

Item {
    property font value: Qt.font({family: "Demo", pixelSize: 16})
    property font other: Qt.font({family: "Demo", pixelSize: 16})

    Component.onCompleted: {
        let next = Qt.font({family: "Demo", pixelSize: 16})
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.bold = true } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
