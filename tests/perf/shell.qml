import QtQuick
import Quickshell

// One window for each case of run.py, chosen by PERF_CASE.
ShellRoot {
    id: root
    readonly property string what: Quickshell.env("PERF_CASE") || "idle"
    property int frames: 0
    FloatingWindow {
        id: window
        title: "perf " + root.what
        implicitWidth: 1050
        implicitHeight: 780
        color: "#141218"
        Loader {
            anchors.fill: parent
            sourceComponent: root.what === "scroll" ? list : month
        }
        Component { id: list; List {} }
        Component { id: month; Month {} }
        Rectangle {
            visible: root.what === "animation"
            anchors { right: parent.right; bottom: parent.bottom; margins: 20 }
            width: 48
            height: 48
            radius: 12
            color: "#d0bcff"
            RotationAnimation on rotation { running: root.what === "animation"; from: 0; to: 360; duration: 1500; loops: Animation.Infinite }
        }
        PopupWindow {
            id: popup
            anchor.window: window
            anchor.rect.x: 300
            anchor.rect.y: 200
            implicitWidth: 280
            implicitHeight: 320
            color: "transparent"
            Rectangle {
                anchors.fill: parent
                radius: 14
                color: "#2b2930"
                NumberAnimation on scale { id: growth; running: false; from: 0.9; to: 1; duration: 200 }
                Column {
                    anchors { fill: parent; margins: 12 }
                    Repeater { model: 10; Text { required property int index; height: 28; color: "#e6e0e9"; font.pixelSize: 14; text: "Choice " + index } }
                }
            }
        }
        Timer {
            running: root.what === "popup" || root.what === "growth"
            interval: 250
            repeat: true
            onTriggered: {
                popup.visible = !popup.visible;
                if (popup.visible && root.what === "growth")
                    growth.restart();
            }
        }
        // The second tick follows the first frame. With nothing else to draw, none comes after it.
        FrameAnimation {
            running: root.frames < 2 || root.what === "scroll" || root.what === "animation"
            onTriggered: if (++root.frames === 2) console.info("PERF shown")
        }
    }
    Timer { running: root.what !== "idle"; interval: 500; repeat: true; onTriggered: console.info("PERF frames", root.frames) }
}
