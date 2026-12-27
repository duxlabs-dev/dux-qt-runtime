import QtQuick

Item {
    property var source
    property real implicitSize: 0
    property bool asynchronous
    property bool mipmap
    property Image backer: Image {}
    property int status: 0

    implicitWidth: implicitSize
    implicitHeight: implicitSize
}
