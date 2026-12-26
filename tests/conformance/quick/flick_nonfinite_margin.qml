import QtQuick

Flickable {
    width: 100; height: 100
    contentWidth: 200; contentHeight: 200
    Component.onCompleted: {
        contentX = 12
        leftMargin = NaN
        console.log(leftMargin, contentX, horizontalOvershoot)
        leftMargin = 0
        console.log(leftMargin, contentX, horizontalOvershoot)
        Qt.quit()
    }
}
