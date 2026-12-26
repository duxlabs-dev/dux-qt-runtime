import QtQuick

Window {
    visible: true
    property int remaining: 3
    width: 80; height: 80
    Instantiator {
        id: factory
        asynchronous: true
        model: 3
        delegate: QtObject {
            required property int index
            Component.onCompleted: console.log("complete", index)
        }
        onObjectAdded: (i, obj) => {
            console.log("added", i)
            if (--remaining === 0) Qt.quit()
        }
    }
    Component.onCompleted: console.log("root", factory.count)
}
