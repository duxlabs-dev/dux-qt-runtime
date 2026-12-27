import QtQuick
import QtQuick.Templates as T

// Buttons keep the presses of other mouse buttons from a MouseArea behind them. Does a TapHandler there get them?
Window {
    width: 800; height: 100; visible: true
    property var input: {
        const all = []
        for (const x of [30, 130, 230, 330, 430, 530, 630, 730])
            for (const button of ["right", "forward", "left"])
                all.push("call next", `press ${x} 30 ${button}`, `release ${x} 30 ${button}`)
        return all
    }
    property int step: 0
    function next() { console.log(["strong", "tab", "tab, area", "no focus", "strong, no handler", "tab, no handler", "click", "none, no handler"][Math.floor(step / 3)], ["right", "forward", "left"][step++ % 3]) }
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        onPressed: e => console.log("behind pressed", e.button)
        onReleased: e => console.log("behind released", e.button)
        onClicked: e => console.log("behind clicked", e.button)
        onCanceled: console.log("behind canceled")
    }
    Item {
        anchors.fill: parent
        TapHandler {
            acceptedButtons: Qt.RightButton | Qt.ForwardButton
            onTapped: (point, button) => console.log("tapped", button)
            onGrabChanged: (t, p) => console.log("tap grab", t)
        }
    }
    component Knob: T.CheckBox {
        id: knob
        property bool drags: true
        width: 60; height: 60
        checkable: false
        hoverEnabled: true
        focusPolicy: Qt.StrongFocus
        onPressed: console.log("pressed")
        onClicked: console.log("clicked")
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        background: Rectangle {
            DragHandler {
                target: null
                enabled: knob.drags
                dragThreshold: 0
                acceptedButtons: Qt.AllButtons & ~Qt.LeftButton
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                grabPermissions: knob.pressed ? PointerHandler.CanTakeOverFromItems : PointerHandler.TakeOverForbidden
            }
        }
    }
    Knob {}
    Knob { x: 100; focusPolicy: Qt.TabFocus }
    Knob {
        x: 200
        focusPolicy: Qt.TabFocus
        MouseArea { anchors.fill: parent; acceptedButtons: Qt.NoButton; hoverEnabled: true }
    }
    Knob { x: 300; focusPolicy: Qt.NoFocus }
    Knob { x: 400; drags: false }
    Knob { x: 500; drags: false; focusPolicy: Qt.TabFocus }
    Knob { x: 600; focusPolicy: Qt.ClickFocus }
    Knob { x: 700; drags: false; focusPolicy: Qt.NoFocus; checkable: true }
}
