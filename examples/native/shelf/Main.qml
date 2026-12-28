import QtQuick

Window {
    title: "Folio"
    width: 1024
    height: 564
    visible: true
    color: Library.background

    Column {
        anchors.centerIn: parent
        spacing: 28
        Text {
            text: Library.query ? "Search results" : "Continue reading"
            color: Library.ink
            font.pixelSize: 32
            font.bold: true
        }
        Row {
            spacing: 36
            Book {
                title: "A Longer Evening"; author: "Alma Finch"; volume: 1
                sky: "#d16d50"; light: "#ffdda0"; land: "#7d3035"; progress: 68
            }
            Book {
                title: "Low Water"; author: "Emil Rose"; volume: 2
                sky: "#39877f"; light: "#b9edcd"; land: "#144253"; progress: 42
            }
            Book {
                title: "The Second Moon"; author: "Lena Gray"; volume: 3
                sky: "#7364b1"; light: "#ffd1d8"; land: "#392e69"; progress: 21
            }
        }
        Text {
            text: Library.minutes < 30 ? (30 - Library.minutes) + " minutes left to reach today’s goal" : "Daily goal reached"
            color: Library.accent
            font.pixelSize: 15
        }
    }
}
