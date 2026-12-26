import QtQuick

Item {
    function spin() {
        if (loader.status === Loader.Loading)
            return Qt.callLater(spin);
        console.log("ready", loader.item.count);
        Qt.quit();
    }
    Loader {
        id: loader
        asynchronous: true
        sourceComponent: Column {
            property alias count: many.count
            Repeater { id: many; model: 50; Item { Item { } } }
        }
    }
    Component.onCompleted: spin()
}
