import QtQuick
import "nested_scope_root"

Item {
    property string token: "outer"
    Part { id: part }
    Component.onCompleted: { console.log(part.result); Qt.quit() }
}
