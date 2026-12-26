import QtQuick

Window {
    id: win
    visible: true; width: 400; height: 300; title: "Roles"
    property var roles: [...Array(63).keys(), 128, 129, 130, 131, 132, 133, 134, 135, 1028, 1038, 1040, 1044, 1051, 1068, 1073, 65535]
    Repeater {
        model: win.roles
        Item {
            required property int modelData
            property bool checked: true
            property bool checkable: true
            property string text: "text"
            property real value: 2
            property real from: 1
            property real to: 5
            property real stepSize: 1
            width: 10; height: 10
            Accessible.role: modelData
            Accessible.id: "" + modelData
        }
    }
}
