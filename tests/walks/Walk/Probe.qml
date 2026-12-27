import QtQuick
import QtQuick.Window
import Quickshell

Item {
    id: probe
    property string where
    width: 0; height: 0
    readonly property Item focusItem: Window.activeFocusItem
    readonly property var win: Window.window
    readonly property var shell: QsWindow.window
    Component.onCompleted: Registry.add(probe)
    Component.onDestruction: Registry.remove(probe)
}
