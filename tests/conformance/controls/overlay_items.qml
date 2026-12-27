import QtQuick
import QtQuick.Controls.Basic

Window {
    id: win
    visible: true; width: 300; height: 220
    Rectangle { id: card; width: 100; height: 50; color: "red"; onVisibleChanged: console.log("card", visible) }
    Popup { id: pop; parent: Overlay.overlay; width: 80; height: 40; enter: Transition {} exit: Transition {} }

    function report(what) {
        const o = win.Overlay.overlay
        console.log(what, o.visible, card.visible, pop.visible)
    }
    Timer { interval: 30; running: true; onTriggered: win.run() }
    function run() {
        report("empty")
        const back = card.parent
        card.parent = win.Overlay.overlay
        report("card in")
        pop.open()
        report("popup open")
        card.parent = back
        report("card out")
        pop.close()
        report("popup closed")
        card.visible = false
        card.parent = win.Overlay.overlay
        report("hidden card in")
        card.visible = true
        report("shown")
        card.parent = null
        report("gone")
        Qt.quit()
    }
}
