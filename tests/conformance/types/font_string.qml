import QtQuick

Item {
    property font value

    Component.onCompleted: {
        try { value = "Demo" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
