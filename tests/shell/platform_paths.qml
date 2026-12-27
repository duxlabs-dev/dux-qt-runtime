import QtQuick
import Quickshell
import Qt.labs.platform as Platform

// The paths of Qt.labs.platform are there without an import of QtCore.
ShellRoot {
    Component.onCompleted: console.log(Platform.StandardPaths.writableLocation(Platform.StandardPaths.HomeLocation).toString().startsWith("file:///"))
    Timer { running: true; interval: 100; onTriggered: Qt.quit() }
}
