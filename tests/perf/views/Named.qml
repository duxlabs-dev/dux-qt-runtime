import QtQuick

Rectangle {
    required property string t
    width: 400
    height: 40
    Text {
        text: parent.t
    }
}
