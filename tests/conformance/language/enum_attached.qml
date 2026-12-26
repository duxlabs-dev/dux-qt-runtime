import QtQuick

Item {
    Component.onCompleted: {
        console.log(Qt.Horizontal, Qt.Vertical, Qt.AlignCenter, Qt.LeftButton, Text.AlignRight, Item.BottomRight)
        Qt.quit()
    }
}
