import QtQuick
import QtQuick.Controls
Item {
    StackView {
        id: stack
        width: 100; height: 40
        pushEnter: Transition { PauseAnimation { duration: 35 } }
        pushExit: Transition { PauseAnimation { duration: 15 } }
        onBusyChanged: console.log("busy", busy)
    }
    Item { id: a; StackView.onDeactivating: console.log("deactivating"); StackView.onDeactivated: console.log("deactivated") }
    Item { id: b; StackView.onActivating: console.log("activating"); StackView.onActivated: console.log("activated") }
    Component.onCompleted: {
        stack.push(a, StackView.Immediate)
        stack.push(b, StackView.PushTransition)
        console.log(stack.busy, a.visible, b.visible)
    }
    Timer {
        running: true; interval: 120
        onTriggered: {
            console.log(stack.busy, a.visible, b.visible)
            Qt.quit()
        }
    }
}
