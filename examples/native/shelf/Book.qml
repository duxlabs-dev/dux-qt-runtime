import QtQuick

Column {
    id: book
    required property string title
    required property string author
    required property color sky
    required property color land
    required property color light
    required property int progress
    required property int volume
    width: 264
    spacing: 12
    visible: (title + " " + author).toLowerCase().indexOf(Library.query.toLowerCase()) >= 0
    Rectangle {
        width: book.width; height: 238
        radius: 15
        color: book.sky
        Item {
            anchors.fill: parent
            anchors.margins: 16
            clip: true
            Rectangle {
                x: book.volume === 2 ? 55 : 112; y: 24
                width: 104; height: width; radius: width / 2
                color: book.light
            }
            Repeater {
                model: 4
                Rectangle {
                    required property int index
                    width: 300; height: 290
                    x: index % 2 ? 82 : -124
                    y: 90 + index * 28
                    radius: book.volume === 2 ? 106 : 0
                    rotation: book.volume === 3 ? 45 : 24
                    color: index % 2 ? book.land : book.light
                    opacity: index < 2 ? 0.62 : 1
                }
            }
            Text {
                x: 6; y: 2
                text: "Nº  0" + book.volume
                font.pixelSize: 14
                font.bold: true
                color: book.light
            }
        }
    }
    Text { text: book.title; font.pixelSize: 22; font.bold: true; color: Library.ink }
    Text { text: book.author; font.pixelSize: 15; color: Library.muted }
    Rectangle {
        width: parent.width; height: 5; radius: 3
        color: Library.track
        Rectangle { width: parent.width * book.progress / 100; height: 5; radius: 3; color: book.sky }
    }
    Text { text: book.progress + "% read"; font.pixelSize: 13; color: Library.muted }
}
