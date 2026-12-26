import QtQuick

Item {
    Component.onCompleted: {
        let c = Qt.createComponent("QtQuick", "Rectangle", Component.PreferSynchronous)
        console.log(c.status)
        let item = c.createObject(this, {width: 9, color: "red"})
        console.log(item.width, item.color)
        Qt.quit()
    }
}
