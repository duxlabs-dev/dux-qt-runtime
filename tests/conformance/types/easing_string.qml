import QtQuick

Item {
    NumberAnimation { id: anim; easing.type: Easing.InQuad }
    property alias value: anim.easing

    Component.onCompleted: {
        try { value = "InQuad" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
