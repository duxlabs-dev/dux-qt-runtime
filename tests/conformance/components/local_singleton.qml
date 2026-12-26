import QtQuick
import "local_singleton" as Local

Item {
    property int result: Local.Store.count * 2
    Component.onCompleted: {
        console.log(result)
        Local.Store.increment()
        console.log(result, Local.Store.count)
        Qt.quit()
    }
}
