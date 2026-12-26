import QtQuick

// An id wins over a property of the object it is read on, but not from within a component of its own.
Item {
    id: top
    property int n: 5
    Item { objectName: "beside"; Component.onCompleted: console.log(objectName, top.n) }
    Component { id: item; Item { objectName: "in a component"; Component.onCompleted: console.log(objectName, top.n) } }
    Component { id: plain; QtObject { objectName: "without the property"; Component.onCompleted: console.log(objectName, top.n) } }
    Loader { sourceComponent: QtObject { objectName: "in a Loader"; Component.onCompleted: console.log(objectName, top.n) } }
    Component.onCompleted: {
        item.createObject(top)
        plain.createObject(top)
        Qt.callLater(Qt.quit)
    }
}
