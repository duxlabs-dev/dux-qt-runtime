import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item {
    id: root
    width: 200; height: 200
    ToolTip { id: late; delay: 300; text: "a" }
    ToolTip { id: brief; timeout: 300; text: "b" }
    Item { id: item; ToolTip.text: "c"; ToolTip.delay: 300; ToolTip.timeout: 300 }
    TestCase {
        name: "TipTimes"
        when: windowShown
        function test_delay() {
            late.open(); console.log("opened", late.visible)
            wait(600); console.log("later", late.visible)
            late.close()
            late.visible = true; wait(50); late.visible = false
            wait(600); console.log("given up", late.visible)
            late.show("x"); console.log("shown", late.visible)
            wait(600); console.log("later", late.visible, late.text)
            late.hide()
        }
        function test_timeout() {
            brief.open(); console.log("opened", brief.visible)
            wait(600); console.log("later", brief.visible)
            brief.timeout = -1
            brief.open(); wait(600); console.log("without", brief.visible)
            brief.timeout = 50; wait(400); console.log("given one", brief.visible)
        }
        function test_attached() {
            item.ToolTip.visible = true; console.log("asked", item.ToolTip.visible)
            wait(450); console.log("there", item.ToolTip.visible)
            wait(600); console.log("gone", item.ToolTip.visible)
        }
    }
}
