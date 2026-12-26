import QtQuick

Item {
    property font value: Qt.font({family: "Demo", pixelSize: 16})

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
