import QtQuick
import Reading

Window {
    id: window
    title: "Reading log"
    width: 360
    height: 240
    visible: true
    color: "#161b23"

    readonly property string family: Qt.application.font.family
    readonly property color surface: "#252e3b"
    readonly property color muted: "#465365"
    property int books: 2
    readonly property color accent: books === 5 ? "#ffc879" : "#91dfd0"

    Column {
        anchors.centerIn: parent
        spacing: 16

        ProgressCard {
            count: window.books
            theme: window
        }
        ProgressPill {
            anchors.horizontalCenter: parent.horizontalCenter
            count: window.books
            theme: window
            activeFocusOnTab: true
            onAdvanced: window.books = (window.books + 1) % 6
        }
        ReadingNote {
            anchors.horizontalCenter: parent.horizontalCenter
        }
    }
}
