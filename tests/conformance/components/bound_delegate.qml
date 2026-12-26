pragma ComponentBehavior: Bound
import QtQuick

Item {
    property string prefix: "item"
    Repeater {
        model: ["a", "b"]
        delegate: Item {
            required property int index
            required property string modelData
            Component.onCompleted: console.log(prefix, index, modelData)
        }
    }
    Component.onCompleted: Qt.quit()
}
