import QtQuick
import "required_external"

Item {
    Part { id: p; n: 4 }
    Component.onCompleted: { console.log(p.n, p.value); Qt.quit() }
}
