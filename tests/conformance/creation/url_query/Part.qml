import QtQuick
QtObject { property string at: Qt.resolvedUrl("x.png").toString().split("/").slice(-2).join("/") }
