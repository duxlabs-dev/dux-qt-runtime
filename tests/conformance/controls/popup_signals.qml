import QtQuick
import QtQuick.Controls.Basic

// What a popup says while it opens and closes, with transitions and without.
Window {
    visible: true; width: 200; height: 200
    component P: Popup {
        id: p
        property string name
        function say(what) { console.log(name, what, "visible", visible, "opened", opened) }
        width: 60; height: 60
        onAboutToShow: say("about to show")
        onAboutToHide: say("about to hide")
        onVisibleChanged: say("visible changed")
        onOpenedChanged: say("opened changed")
        onOpened: say("opened")
        onClosed: say("closed")
    }
    P { id: plain; name: "plain"; enter: null; exit: null }
    P {
        id: moving; name: "moving"
        enter: Transition { ScriptAction { script: moving.say("enter starts") } PauseAnimation { duration: 60 } }
        exit: Transition { ScriptAction { script: moving.say("exit starts") } PauseAnimation { duration: 60 } }
    }
    SequentialAnimation {
        running: true
        PauseAnimation { duration: 50 }
        ScriptAction { script: { plain.open(); plain.say("after open"); plain.close(); plain.say("after close") } }
        ScriptAction { script: { plain.visible = true; plain.visible = false } }
        ScriptAction { script: { moving.open(); moving.say("after open") } }
        PauseAnimation { duration: 200 }
        ScriptAction { script: { moving.close(); moving.say("after close") } }
        PauseAnimation { duration: 200 }
        ScriptAction { script: { moving.open(); moving.close(); moving.say("both") } }
        PauseAnimation { duration: 200 }
        ScriptAction { script: { moving.open(); moving.say("again") } }
        PauseAnimation { duration: 30 }
        ScriptAction { script: { moving.close(); moving.say("cut short") } }
        PauseAnimation { duration: 30 }
        ScriptAction { script: { moving.open(); moving.say("back") } }
        PauseAnimation { duration: 200 }
        ScriptAction { script: Qt.quit() }
    }
}
