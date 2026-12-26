import QtQuick
import "like_a_handler"

// A property declared with the name of a handler: its value is that handler when the object has the signal, and nothing
// when it only declares a property of the signal's name.
Item {
    id: root
    property int n: 3
    property color accent: "red"
    property color onAccent: "#" + "ff0000"
    readonly property int onLater: n + 1
    property int later
    property var onMade: ({ x: 1 })
    property QtObject made
    property QtObject onObject: QtObject {}
    property QtObject object
    property list<QtObject> onObjects: [ QtObject {} ]
    property list<QtObject> objects

    signal told()
    property int onTold: { console.log("told", n); return n + 1 }
    signal asked()
    property var onAsked: () => console.log("asked")

    property int changes: 1
    property int onChangesChanged: { console.log("changes", changes); return 5 }
    property int onWidthChanged: { console.log("width", width); return 5 }

    // Nothing of these names is declared here.
    property int onFree: n + 1
    property string onText: "text"
    property int onHeight: n + 2
    property var onFunction: () => 6
    property alias other: root.n
    property int onOther: n + 3
    function method() {}
    property int onMethod: n + 4

    Handled { id: t; onQ: root.n + 5; onR: { console.log("t.r"); return 7 } onS: 8 }
    Handled { id: u; property int s; onS: root.n; onQ: 9 }

    Component.onCompleted: {
        console.log(onAccent, onLater, onMade, onObject, onObjects.length)
        console.log(onTold, onAsked, onChangesChanged, onWidthChanged)
        console.log(onFree, onText, onHeight, onFunction(), onOther, onMethod)
        console.log(t.onQ, t.onR, t.onS, u.onS, u.onQ)
        told()
        asked()
        t.r()
        changes = 2
        width = 20
        n = 10
        onAccent = "blue"
        console.log(onAccent, onTold, onChangesChanged, onFree, onHeight, onOther, onMethod, t.onQ, u.onS)
        Qt.quit()
    }
}
