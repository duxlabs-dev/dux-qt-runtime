pragma Singleton
import QtQuick
QtObject {
    property bool light: true
    property color text: light ? "#102030" : "#f0e0d0"
    property real scale: 1
    property var locale: Qt.locale("en_US")
    property int reads: 0
    readonly property font title: Qt.font({ family: "Sans", pixelSize: Math.round(12 * scale) })
    property QtObject current: null
    // Settles late, and tells of it.
    readonly property int size: Math.round(20 * scale)
}
