import QtQuick
import "script_imports"
import "script_imports/Plain.js" as Plain
import "script_imports/Own.js" as Own

// A script without imports sees the types of its importer, one with imports only its own.
Item {
    id: root
    property string name: ""
    property int count: Plain.late(name)
    onCountChanged: console.log("count", count)
    Component.onCompleted: {
        console.log(Plain.names())
        console.log(Own.names())
        name = "a"
        Limits.values = [1]
        Qt.quit()
    }
}
