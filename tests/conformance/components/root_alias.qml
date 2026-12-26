import QtQuick
import "root_alias"

Item {
    Part { id: p; label: "start" }
    Component.onCompleted: {
        console.log(p.label, p.content.objectName)
        p.content.objectName = "next"
        console.log(p.label)
        Qt.quit()
    }
}
