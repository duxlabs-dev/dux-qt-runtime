import QtQuick
import QtQuick.Templates as T

Window {
    id: win
    visible: true
    width: 400
    height: 400
    property var input: {
        const all = [];
        for (const b of ["left", "right"])
            for (let i = 0; i < 9; i++) {
                all.push("press 20 " + (i * 40 + 20) + " " + b, "wait 20", "release 20 " + (i * 40 + 20) + " " + b, "wait 20");
                all.push("press 300 20", "release 300 20", "wait 20");
            }
        return all;
    }
    component F: T.Control {
        width: 100
        height: 38
        focusPolicy: Qt.StrongFocus
        onActiveFocusChanged: console.log(objectName, activeFocus, focusReason)
    }
    Column {
        spacing: 2
        F { objectName: "control" }
        F { objectName: "tap"; TapHandler { onTapped: console.log("tapped") } }
        F { objectName: "hover"; HoverHandler {} }
        F { objectName: "area"; MouseArea { anchors.fill: parent; onPressed: console.log("area pressed") } }
        Rectangle { width: 100; height: 38; focusPolicy: Qt.StrongFocus; onActiveFocusChanged: console.log("rectangle", activeFocus) }
        MouseArea { width: 100; height: 38; focusPolicy: Qt.StrongFocus; onActiveFocusChanged: console.log("mouse area", activeFocus); onPressed: console.log("own area pressed") }
        T.AbstractButton { width: 100; height: 38; focusPolicy: Qt.StrongFocus; onActiveFocusChanged: console.log("button", activeFocus, focusReason) }
        T.TextField { width: 100; height: 38; onActiveFocusChanged: console.log("field", activeFocus, focusReason) }
        T.Slider { width: 100; height: 38; focusPolicy: Qt.StrongFocus; onActiveFocusChanged: console.log("slider", activeFocus, focusReason) }
    }
    TextInput { id: elsewhere; focus: true; x: 200; width: 200; height: 40 }
}
