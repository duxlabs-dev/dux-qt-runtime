import QtQuick
import "overridden_binding"

Item {
    property int seed: 9
    Part { id: part; value: seed }
    Component.onCompleted: {
        console.log(part.value)
        part.n = 4
        seed++
        console.log(part.value)
        Qt.quit()
    }
}
