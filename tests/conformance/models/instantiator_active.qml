import QtQuick

Item {
    Instantiator {
        id: factory
        active: false
        model: 2
        delegate: QtObject { required property int index }
        onObjectAdded: (i,obj) => console.log("add", i, obj.index)
        onObjectRemoved: (i,obj) => console.log("remove", i, obj.index)
    }

    Component.onCompleted: {
        console.log(factory.count)
        factory.active = true
        console.log(factory.count, factory.object === factory.objectAt(0))
        factory.active = false
        console.log(factory.count, factory.object)
        Qt.quit()
    }
}
