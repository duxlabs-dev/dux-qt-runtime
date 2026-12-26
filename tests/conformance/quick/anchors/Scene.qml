import QtQuick

Item {
    width: 201; height: 103

    Component.onCompleted: {
        const box = children[0]
        console.log(box.x, box.y, box.width, box.height)
        width += 11
        height += 7
        console.log(box.x, box.y, box.width, box.height)
        Qt.quit()
    }
}
