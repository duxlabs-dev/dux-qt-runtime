import QtQuick
import "library_scope/Read.js" as Script

Item {
    id: root
    property int value: 42
    Component.onCompleted: { console.log(Script.inspect()); Qt.quit() }
}
