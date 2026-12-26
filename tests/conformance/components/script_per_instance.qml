import QtQuick
import "script_per_instance"

Item {
    Part { id: a }
    Part { id: b }
    Component.onCompleted: {
        console.log(a.next(), b.next(), a.next(), b.next())
        Qt.quit()
    }
}
