import QtQuick

Item {
    NumberAnimation { id: anim; easing.type: Easing.InQuad }
    property alias value: anim.easing
    NumberAnimation { id: otherAnim; easing.type: Easing.InQuad }
    property alias other: otherAnim.easing

    Component.onCompleted: {
        let next = ({type: Easing.InQuad})
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.type = Easing.OutCubic } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
