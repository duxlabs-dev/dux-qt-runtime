import QtQuick

Window {
    visible: true
    width: 80; height: 80
    Instantiator {
        id: factory
        asynchronous: true
        model: 3
        delegate: QtObject {}
        onCountChanged: console.log("count", count)
        onObjectAdded: function(i, obj) {
            console.log("added", i, count)
            if (i === 0) Qt.quit()
        }
    }
    Component.onCompleted: console.log("pending", factory.count, factory.object)
}
