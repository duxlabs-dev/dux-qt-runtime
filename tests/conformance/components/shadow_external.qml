import QtQuick
import "shadow_external"

Item {
    property int n: 1
    Part { id: child }
    Component.onCompleted: { console.log(n, child.n, child.result); Qt.quit() }
}
