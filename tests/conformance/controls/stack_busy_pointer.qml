import QtQuick
import QtQuick.Controls.Basic

// What the pages of a StackView hear of the mouse while it moves from one to the other.
Window {
    id: win
    visible: true
    width: 400; height: 300
    property var input: ["wait 200", "move 380 280", "call push", "wait 100", "click 50 50", "click 50 150", "click 250 50", "click 250 150", "wheel 250 150 0 -120 0 0", "wait 500", "call look",
        "click 50 50", "click 50 150", "click 250 50", "click 250 150", "move 380 280", "wait 50",
        "press 50 50", "call replace", "wait 100", "release 50 50", "wait 500", "call look",
        "click 50 50", "wait 50", "click 50 150", "wait 50", "call pop", "wait 100", "click 250 50", "call look", "wait 500", "click 250 50"]
    function push() { console.log("push"); stack.push(two) }
    function replace() { console.log("replace"); stack.replace(three) }
    function pop() { console.log("pop"); stack.pop() }
    function look() { console.log("busy", stack.busy, stack.currentItem === two ? "two" : stack.currentItem === three ? "three" : "one") }

    TapHandler { onTapped: console.log("tap behind") }
    StackView {
        id: stack
        width: 350; height: 250
        initialItem: one
        component Still: Transition { NumberAnimation { property: "x"; from: 0; to: 0; duration: 400 } }
        pushEnter: Still {}
        pushExit: Still {}
        popEnter: Still {}
        popExit: Still {}
        replaceEnter: Still {}
        replaceExit: Still {}
    }
    component Page: Item {
        id: page
        property string name
        visible: false
        MouseArea { width: 100; height: 100; onPressed: console.log(page.name, "pressed"); onClicked: console.log(page.name, "clicked"); onCanceled: console.log(page.name, "canceled") }
        Button { y: 110; width: 100; height: 80; text: "b"; onClicked: console.log(page.name, "button") }
        Item { x: 200; width: 100; height: 100; TapHandler { onTapped: console.log(page.name, "tapped") } }
        Item { x: 200; y: 110; width: 100; height: 100; WheelHandler { onWheel: console.log(page.name, "wheel") } }
    }
    Page { id: one; name: "one" }
    Page { id: two; name: "two" }
    Page { id: three; name: "three" }
}
