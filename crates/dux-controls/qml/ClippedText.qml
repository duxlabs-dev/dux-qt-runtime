import QtQuick
Text {
    property real clipX
    property real clipY
    property real clipWidth: width
    property real clipHeight: height
    clip: true
}
