import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow {
    id: win
    width: 400
    height: 400
    visible: true
    font.pixelSize: 23
    Pane {
        id: pane
        font.pixelSize: 31
        ComboBox { id: combo; model: ["a", "b"]; font.italic: true }
        Button { id: button; text: "a"; ToolTip.text: "tip"; ToolTip.visible: true }
        Popup { id: popup; font.italic: true; Popup { id: nested; Label { id: deep } } }
        Menu { id: menu; font.pixelSize: 19; MenuItem { id: entry; text: "a" } Menu { id: sub; title: "s"; MenuItem { id: below; text: "b" } } }
        Text { id: text; font: button.font }
        Button { id: copy; font: popup.font }
        Button { id: named; font: Qt.font({ bold: true }) }
        Button { id: bound; font.pixelSize: win.width / 10 }
    }
    function size(i) { return i.font.pixelSize + (i.font.italic ? " italic" : "") + (i.font.bold ? " bold" : "") + (i.font.weight === Font.DemiBold ? " demi" : "") }
    function say(what) {
        const view = combo.popup.contentItem
        console.log(what, "combo", size(combo), size(combo.popup), size(view.itemAtIndex(0)), size(view.itemAtIndex(1)))
        console.log("popups", size(popup), size(nested), size(deep))
        console.log("menu", size(menu), size(entry), size(sub), size(below))
        console.log("others", size(text), size(copy), size(named), size(bound))
    }
    Timer {
        interval: 100
        running: true
        onTriggered: {
            win.say("start")
            console.log("tip", win.size(button.ToolTip.toolTip))
            win.font.pixelSize = 27
            win.width = 500
            win.say("window")
            pane.font.pixelSize = 35
            win.say("pane")
            combo.font.pixelSize = 15
            popup.font.pixelSize = 16
            win.say("own")
            Qt.quit()
        }
    }
    Component.onCompleted: { combo.popup.open(); popup.open(); nested.open() }
}
