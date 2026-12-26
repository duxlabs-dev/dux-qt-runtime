import QtQuick
import QtQuick.Controls

// A style's bar is there while it is used and there is something to scroll, and goes a moment after.
Item {
    id: root
    width: 200; height: 200
    Flickable { width: 100; height: 100; contentHeight: 50; ScrollBar.vertical: ScrollBar { id: needless } }
    Flickable { width: 100; height: 100; contentHeight: 500; ScrollBar.vertical: ScrollBar { id: needed } }
    Flickable { width: 100; height: 100; contentHeight: 50; ScrollBar.vertical: ScrollBar { id: always; policy: ScrollBar.AlwaysOn } }
    Flickable { width: 100; height: 100; contentHeight: 500; ScrollIndicator.vertical: ScrollIndicator { id: indicator } }
    Flickable { width: 100; height: 100; contentHeight: 500
        ScrollBar.vertical: ScrollBar { id: own; contentItem: Rectangle { implicitWidth: 5; implicitHeight: 5 } } }
    ScrollView { id: view; width: 100; height: 100; contentWidth: availableWidth; Item { implicitHeight: 40; implicitWidth: 20 } }
    readonly property var all: [needless, needed, always, indicator, own, view.ScrollBar.vertical]
    function tell(when: string): void {
        console.log(when, all.map(b => b.contentItem.opacity === 0 || b.contentItem.opacity === 0.75 || b.contentItem.opacity === 1
            ? b.contentItem.opacity : "between").join(" "))
    }
    Component.onCompleted: tell("made")
    SequentialAnimation {
        running: true
        PauseAnimation { duration: 60 }
        ScriptAction { script: { root.tell("idle"); for (const b of root.all) b.active = true; root.tell("active") } }
        PauseAnimation { duration: 60 }
        ScriptAction { script: { for (const b of root.all) b.active = false; root.tell("left") } }
        PauseAnimation { duration: 300 }
        ScriptAction { script: { root.tell("soon after"); needed.active = true; needed.active = false } }
        PauseAnimation { duration: 260 }
        ScriptAction { script: root.tell("going") }
        PauseAnimation { duration: 500 }
        ScriptAction { script: { root.tell("gone"); always.policy = ScrollBar.AsNeeded; needless.active = true; needless.size = 0.5; root.tell("changed") } }
        PauseAnimation { duration: 900 }
        ScriptAction { script: { root.tell("end"); Qt.quit() } }
    }
}
