import QtQuick

Flickable {
    width: 100; height: 100; contentWidth: 200; contentHeight: 200
    Component.onCompleted: {
        for (let n of [20, NaN, Infinity, -Infinity, 15]) {
            contentX = n
            contentY = n
            console.log(contentX, contentY)
        }
        Qt.quit()
    }
}
