import QtQuick

MouseArea {
    Component.onCompleted: {
        console.log(mouseX, mouseY, containsMouse, pressed, enabled, scrollGestureEnabled, pressedButtons, acceptedButtons)
        console.log(hoverEnabled, preventStealing, propagateComposedEvents, cursorShape, containsPress, pressAndHoldInterval)
        console.log(drag.target, drag.axis, drag.active, drag.threshold, drag.minimumX < -1e300, drag.maximumY > 1e300)
        console.log(MouseArea.Center, Drag.XAndYAxis, Drag.Internal, Drag.None, Drag.Automatic)
        Qt.quit()
    }
}
