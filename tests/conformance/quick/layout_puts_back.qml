import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// When what a program has moved in a layout goes back: with every change below it, and in the page of a stack with one
// of the stack, but not when only the layout around it is arranged again.
Window {
    id: root
    visible: true
    width: 400; height: 300
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    ColumnLayout {
        id: outer
        B { id: first; implicitWidth: 100 }
        RowLayout { B { id: deep } }
        B { id: other }
    }
    RowLayout {
        id: around; x: 150
        ColumnLayout { Layout.fillWidth: false; B { } B { id: inside } }
        B { id: beside }
    }
    StackLayout {
        id: stack; y: 100
        ColumnLayout { B { } B { id: paged } }
        Row { id: page; B { } }
    }
    function show(what) { console.log(what, first.x, first.width, "|", inside.x, inside.y, "|", paged.x, paged.y) }
    function spoil() { first.width = 30; inside.x = 9; paged.x = 9 }
    property var steps: [
        ["deep", () => deep.implicitHeight = 12],
        ["other", () => other.implicitWidth = 25],
        ["beside", () => beside.implicitWidth = 25],
        ["around", () => around.width = 90],
        ["destroyed", () => beside.destroy()],
        ["page", () => page.Layout.minimumWidth = 60],
        ["stack", () => stack.width = 70],
        ["nothing", () => {}],
    ]
    property int at: -1
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            if (root.at >= 0)
                root.show(root.steps[root.at][0]);
            if (++root.at === root.steps.length)
                return Qt.quit();
            root.spoil();
            root.steps[root.at][1]();
        }
    }
}
