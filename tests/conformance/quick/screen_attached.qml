import QtQuick

// Leaving a window is told to nobody who reads `Screen`; coming into one is.
Window { id: win; width: 100; height: 100; visible: true
    function say(...a) { console.log("  ", ...a) }
    Window { id: other; width: 50; height: 50; visible: true }
    Component { id: c; Item { objectName: "c"
        property int sw: { win.say("run width"); return Screen.width }
        property real d: { win.say("run dpr"); return Screen.devicePixelRatio }
        property string n: { win.say("run name"); return Screen.name }
        property int o: { win.say("run orientation"); return Screen.orientation }
        property real pd: { win.say("run density"); return Screen.pixelDensity }
        Screen.onWidthChanged: win.say("width changed", Screen.width)
        Screen.onNameChanged: win.say("name changed", Screen.name)
        Screen.onDesktopGeometryChanged: win.say("geometry changed")
        function all() { win.say("reads", Screen.width, Screen.height, JSON.stringify(Screen.name), Screen.devicePixelRatio, Screen.orientation, Screen.primaryOrientation, Screen.virtualX, Screen.desktopAvailableWidth, Screen.pixelDensity > 0, Screen.logicalPixelDensity > 0, "own", sw, d, o) }
    } }
    ListModel { id: rows }
    ListView { id: list; anchors.fill: parent; model: rows
        delegate: Item { height: 25
            property int sw: { win.say("row width"); return Screen.width }
            property real d: { win.say("row dpr"); return Screen.devicePixelRatio }
            Component.onDestruction: win.say("ends", sw, d, Screen.width, Screen.devicePixelRatio)
        }
    }
    property var it
    property int n: 0
    Timer { interval: 60; running: true; repeat: true; onTriggered: {
        switch (win.n++) {
        case 0: console.log("-- made outside"); it = c.createObject(null); it.all(); break
        case 1: console.log("-- goes in"); it.parent = win.contentItem; it.all(); break
        case 2: console.log("-- other window"); it.parent = other.contentItem; it.all(); break
        case 3: console.log("-- out"); it.parent = null; it.all(); break
        case 4: console.log("-- in again"); it.parent = win.contentItem; it.all(); break
        case 5: console.log("-- out and in"); it.parent = null; it.parent = win.contentItem; it.all(); break
        case 6: console.log("-- a row"); rows.append({ q: 1 }); list.forceLayout(); break
        case 7: console.log("-- ends"); rows.remove(0); list.forceLayout(); break
        case 8: Qt.quit()
        } } }
}
