import QtQuick
import QtQuick.Controls.Material

// The Material style fades whatever stands for the bar, also an item of one's own. Its binding wins when it changes.
Item {
    id: root
    width: 200; height: 200
    property real own: 0.5
    component F: Flickable { width: 100; height: 100; contentHeight: 500 }
    component S: ScrollBar { contentItem: Rectangle { implicitWidth: 5; implicitHeight: 5; opacity: root.own } }
    F { ScrollBar.vertical: ScrollBar { id: plain } }
    F { ScrollBar.vertical: ScrollBar { id: always; policy: ScrollBar.AlwaysOn } }
    F { ScrollBar.vertical: S { id: mine } }
    F { ScrollBar.vertical: S { id: mineAlways; policy: ScrollBar.AlwaysOn } }
    F { ScrollBar.vertical: S { id: backed; background: Rectangle { opacity: 0.3 } } }
    F { ScrollIndicator.vertical: ScrollIndicator { id: indicator; contentItem: Rectangle { opacity: 0.4 } } }
    readonly property var all: [plain, always, mine, mineAlways, backed, indicator]
    function say(o) { return !o ? "none" : [0, 0.3, 0.4, 0.5, 0.6, 0.75, 1].includes(o.opacity) ? o.opacity : "between" }
    function tell(when: string): void { console.log(when, all.map(b => say(b.contentItem) + "/" + say(b.background)).join(" ")) }
    Component.onCompleted: tell("made")
    SequentialAnimation {
        running: true
        PauseAnimation { duration: 100 }
        ScriptAction { script: root.tell("coming") }
        PauseAnimation { duration: 280 }
        ScriptAction { script: { root.tell("idle"); for (const b of root.all) b.active = true; root.tell("active") } }
        PauseAnimation { duration: 100 }
        ScriptAction { script: root.tell("coming") }
        PauseAnimation { duration: 280 }
        ScriptAction { script: { root.tell("there"); root.own = 0.6; root.tell("changed"); for (const b of root.all) b.active = false; root.tell("left") } }
        PauseAnimation { duration: 2200 }
        ScriptAction { script: root.tell("still") }
        PauseAnimation { duration: 600 }
        ScriptAction { script: { root.tell("gone"); Qt.quit() } }
    }
}
