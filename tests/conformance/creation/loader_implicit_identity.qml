import QtQuick
Item {
    id: root
    property int n: 4
    Loader {
        id: loader
        active: false
        sourceComponent: Item { property int value: root.n }
    }
    Component { id: other; Item { property int value: 9 } }
    Component.onCompleted: {
        const factory = loader.sourceComponent
        console.log(factory === loader.sourceComponent, loader.status, !!loader.item)
        loader.active = true
        console.log(factory === loader.sourceComponent, loader.item.value)
        loader.active = false
        n = 7
        loader.active = true
        console.log(factory === loader.sourceComponent, loader.item.value)
        loader.sourceComponent = other
        console.log(loader.item.value, factory.createObject(root).value)
        Qt.quit()
    }
}
