import QtQuick
import "lib.js" as Lib
Item {
    property Part part: Part {}
    property string here: Qt.resolvedUrl("").toString().split("/").pop()
    property int count: Lib.next()
    Component.onCompleted: nope()
}
