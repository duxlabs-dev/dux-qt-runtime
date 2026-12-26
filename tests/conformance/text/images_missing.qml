// The room of pictures that aren't there.
import QtQuick

Item {
    id: root
    Repeater {
        model: ['a<img src="">b', 'a<img src="" width=8>b', 'a<img src="" height=30>b', 'a<img src="" width=40 height=30>b']
        Text { textFormat: Text.RichText; text: modelData; font { family: "Google Sans Flex"; pixelSize: 16 }
            Component.onCompleted: console.log(text, implicitWidth, implicitHeight) }
    }
    Component.onCompleted: Qt.callLater(Qt.quit)
}
