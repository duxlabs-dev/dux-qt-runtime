import QtQuick

// A window is active along with the ones that belong to it.
Window {
    id: root
    width: 100; height: 100; visible: true
    property var log: []
    function say(what) {
        console.log(what, root.active, child.active, second.active, deep.active, alone.active, "|",
                    inRoot.Window.active, inChild.Window.active, inDeep.Window.active, inAlone.Window.active, "|",
                    inRoot.activeFocus, inChild.activeFocus, inDeep.activeFocus, inAlone.activeFocus, "|", log.join(" "))
        log = []
    }
    Item { id: inRoot; focus: true; onActiveFocusChanged: root.log.push("focus root:" + activeFocus) }
    Window {
        id: child
        width: 50; height: 50; visible: true
        Item { id: inChild; focus: true; onActiveFocusChanged: root.log.push("focus child:" + activeFocus) }
        Window {
            id: deep
            width: 50; height: 50; visible: true
            Item { id: inDeep; focus: true; onActiveFocusChanged: root.log.push("focus deep:" + activeFocus) }
        }
    }
    Window {
        id: second
        width: 50; height: 50; visible: true
    }
    Window {
        id: alone
        transientParent: null
        width: 50; height: 50; visible: true
        Item { id: inAlone; focus: true; onActiveFocusChanged: root.log.push("focus alone:" + activeFocus) }
    }
    property int step: 0
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            const order = [["alone", alone], ["root", root], ["child", child], ["deep", deep], ["second", second], ["alone", alone], ["child", child], ["alone", alone], ["root", root]]
            if (step > 1) root.say(order[step - 1][0])
            else root.log = []
            if (step === order.length) return Qt.quit()
            order[step++][1].requestActivate()
        }
    }
}
