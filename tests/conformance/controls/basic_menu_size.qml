import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 480; height: 320
    property var input: ["call start", "wait 160", "call report", "call resizeMenu", "wait 30", "call report"]
    Menu {
        id: menu
        width: 264
        MenuItem { id: first; text: "Open"; checkable: true; checked: true }
        MenuSeparator { id: rule }
        MenuItem { id: second; text: "Exit"; width: 88 }
    }
    function start() { menu.open() }
    function resizeMenu() { menu.width = 240 }
    function report() {
        console.log(menu.implicitWidth, first.implicitWidth, rule.implicitWidth, first.implicitTextPadding, first.textPadding, second.textPadding)
        console.log(menu.padding, menu.spacing, menu.height, menu.availableWidth, menu.contentItem.width)
        console.log(first.x, first.y, first.width, first.height, first.padding, first.spacing, first.checked)
        console.log(rule.y, rule.width, rule.height, rule.verticalPadding, rule.contentItem.height)
        console.log(second.y, second.width, second.height)
    }
}
