import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T

Item {
    T.Label { id: bare; text: "word" }
    Label {
        id: label
        width: 100; height: 50
        leftInset: 3; topInset: -2; rightInset: 7; bottomInset: 5
        background: Rectangle { implicitWidth: 70; implicitHeight: 15 }
    }
    Component.onCompleted: {
        console.log(bare.color, bare.background === null, label.color, label.linkColor)
        console.log(label.implicitBackgroundWidth, label.implicitBackgroundHeight)
        console.log(label.background.x, label.background.y, label.background.width, label.background.height)
        label.width = 200
        console.log(label.background.width, label.background.parent === label)
        Qt.quit()
    }
}
