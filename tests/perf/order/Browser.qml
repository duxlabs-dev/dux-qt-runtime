pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Quickshell

// The list that scrolls.
ListView {
    id: list
    signal opened()
    clip: true
    model: ScriptModel { values: Entries.shown; objectProp: "name" }
    cacheBuffer: 200
    boundsBehavior: Flickable.StopAtBounds
    header: Item { width: 1; height: 8 }
    section { property: "modelData.kind"; delegate: Text { required property string section; text: section; leftPadding: 16; color: Colors.accent; font.pixelSize: 12 } }
    delegate: Entry { onOpened: list.opened() }
    add: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 150 } }
    displaced: Transition { NumberAnimation { property: "y"; duration: 150 } }
    ScrollBar.vertical: ScrollBar {
        id: bar
        policy: ScrollBar.AsNeeded
        contentItem: Rectangle { implicitWidth: 6; radius: 3; color: Colors.ink; opacity: bar.active ? 0.5 : 0; Behavior on opacity { NumberAnimation { duration: Colors.quick } } }
    }
    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: event => {
            const most = Math.max(0, list.contentHeight - list.height)
            list.contentY = Math.max(list.originY, Math.min(list.originY + most, list.contentY - event.angleDelta.y / 120 * 60))
            event.accepted = true
        }
    }
}
