import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 240; height: 160
    property var input: ["call start", "wait 120", "call change", "wait 120", "call endTips", "wait 180", "call report"]
    Item { id: a; ToolTip.text: "alpha" }
    Item { id: b; ToolTip.text: "beta" }
    function start() {
        console.log(a.ToolTip.toolTip === b.ToolTip.toolTip, a.ToolTip.delay, b.ToolTip.timeout)
        a.ToolTip.visible = true
    }
    function change() {
        report()
        b.ToolTip.show("second")
    }
    function endTips() {
        report()
        b.ToolTip.hide()
    }
    function report() {
        console.log(a.ToolTip.visible, b.ToolTip.visible, a.ToolTip.toolTip.text, b.ToolTip.text)
    }
}
