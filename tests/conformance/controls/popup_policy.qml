import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 260; height: 160
    property var input: ["call start", "click 25 25", "call report", "click 60 60", "call report",
                         "click 220 120", "call report", "call releaseMode", "press 210 120",
                         "call report", "release 210 120", "call report"]
    Item {
        width: 100; height: 100
        Popup {
            id: popup; width: 50; height: 50
            closePolicy: Popup.CloseOnPressOutsideParent
            enter: Transition {}
            exit: Transition {}
        }
    }
    function start() { popup.open() }
    function releaseMode() { popup.modal = true; popup.closePolicy = Popup.CloseOnReleaseOutside; popup.open() }
    function report() { console.log(popup.opened) }
}
