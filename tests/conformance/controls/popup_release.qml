import QtQuick
import QtQuick.Controls.Basic
Window {
    width: 250; height: 200; visible: true
    property var input: ["call start","press 20 20","move 150 80","release 150 80","call report",
                         "call start","press 150 80","move 20 20","release 20 20","call report",
                         "call start","click 150 80","call report"]
    Popup {
        id: pop; width: 80; height: 60
        modal: true; dim: false; closePolicy: Popup.CloseOnReleaseOutside
        enter: Transition {}
        exit: Transition {}
        onClosed: console.log("closed")
    }
    function start() { pop.open() }
    function report() { console.log(pop.opened) }
}
