import QtQuick

// A row without `Component.onDestruction` still tells whoever listens that it leaves.
Window {
    id: win
    width: 100; height: 100; visible: true
    property var seen: []
    property int at: 0
    ListModel { id: rows }
    Component { id: byBinding; Item { height: 25; Item { Item { property bool on: visible; onOnChanged: console.log("  bound", on) } } } }
    Component { id: byHandler; Item { height: 25; Item { visible: false; onVisibleChanged: console.log("  never", visible) } Item { onVisibleChanged: console.log("  hidden", visible) } } }
    Component { id: byParent; Item { height: 25; property bool on: parent !== null; onOnChanged: console.log("  in a parent", on) } }
    Component { id: byWindow; Item { height: 25; Item { property bool on: Window.window !== null; onOnChanged: console.log("  in a window", on) } } }
    Component { id: bySignal; Item { height: 25; Item { onWindowChanged: w => console.log("  window", w !== null) } } }
    Component { id: byFocus; Item { height: 25; FocusScope { focus: true; Item { focus: true; onActiveFocusChanged: console.log("  focus", activeFocus) } } } }
    Component { id: byConnect; Item { id: r; height: 25; Item { id: c } Component.onCompleted: c.visibleChanged.connect(() => console.log("  connected", c.visible)) } }
    Component { id: byOther; Item { height: 25; property Item part: Item { parent: null } Item { id: inner } Component.onCompleted: win.seen = [inner] } }
    Component { id: byEnabled; Item { height: 25; Item { onEnabledChanged: console.log("  enabled", enabled) } } }
    Text { visible: win.seen.length > 0 && win.seen[0] !== null && win.seen[0].visible; onVisibleChanged: console.log("  outside", visible) }
    ListView { id: list; anchors.fill: parent; model: rows; focus: true; enabled: delegate !== byEnabled }
    property var kinds: [["binding", byBinding], ["handler", byHandler], ["parent", byParent], ["window", byWindow], ["signal", bySignal], ["focus", byFocus], ["connect", byConnect], ["outside", byOther], ["enabled", byEnabled]]
    Timer {
        interval: 40; running: true; repeat: true
        onTriggered: {
            const k = win.kinds[win.at >> 1]
            if (!k) { Qt.quit(); return }
            if (win.at++ & 1) { console.log("--", k[0]); rows.remove(0); list.forceLayout(); console.log("  returned") }
            else { rows.clear(); win.seen = []; list.delegate = k[1]; rows.append({ q: 1 }); list.forceLayout() }
        }
    }
}
