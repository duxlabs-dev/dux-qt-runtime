import QtQuick

// A ListView or a GridView takes a row out before its handlers run, others don't. The row and its items hear that.
Window { id: win; width: 100; height: 100; visible: true
    property var made
    property bool quiet: false
    function say(...a) { if (!quiet) console.log("  ", ...a) }
    Component { id: c; Item { id: r; width: 10; height: 10; implicitWidth: 10; implicitHeight: 10; property int n: 1
        property bool vis: visible; onVisChanged: win.say("bound visible", vis)
        property string par: String(parent !== null); onParChanged: win.say("bound parent", par)
        property real pw: parent.width; onPwChanged: win.say("bound parent.width", pw)
        property bool cur: ListView.isCurrentItem || GridView.isCurrentItem || PathView.isCurrentItem; onCurChanged: win.say("bound current", cur)
        property bool view: !!(ListView.view || GridView.view || PathView.view); onViewChanged: win.say("bound view", view)
        onVisibleChanged: win.say("visible", visible, !!parent); onParentChanged: win.say("parent", !!parent, visible); onWindowChanged: w => win.say("window", !!w); onEnabledChanged: win.say("enabled", enabled);
        onActiveFocusChanged: win.say("focus", activeFocus); focus: true
        ListView.onRemove: win.say("remove"); ListView.onIsCurrentItemChanged: win.say("isCurrent", r.ListView.isCurrentItem)
        Item { id: k; width: parent.width; onVisibleChanged: win.say("kid visible", visible, !!r.parent, r.visible); property bool vis: r.visible; onVisChanged: win.say("kid bound", vis); onWindowChanged: w => win.say("kid window", !!w)
          Item { onVisibleChanged: win.say("kid.in visible", visible); Component.onDestruction: win.say("kid.in ends", visible, !!parent) } }
        Item { anchors.fill: parent; onVisibleChanged: win.say("kid2 visible", visible); Component.onDestruction: win.say("kid2 ends", visible, !!parent, width) }
        Component.onDestruction: win.say("ends", visible, !!parent, vis, par, pw, cur, view, width, activeFocus)
    } }
    Item { id: hold; width: 50; height: 50
    ListView { id: list; anchors.fill: parent; delegate: c; focus: true }
    GridView { id: grid; anchors.fill: parent; delegate: c }
    PathView { id: pv; anchors.fill: parent; delegate: c; path: Path { startX: 0; PathLine { x: 100; y: 0 } } }
    Repeater { id: rep; delegate: c }
    Loader { id: loader } }
    Instantiator { id: inst; active: false; delegate: c; onObjectAdded: (i, o) => { o.parent = win.contentItem } }
    ListModel { id: lm; ListElement { q: 1 } ListElement { q: 2 } }
    property var steps: [
        ["list reset", () => { list.model = 1 }, () => { list.model = 0 }],
        ["list remove", () => { list.model = lm; list.forceLayout() }, () => { lm.remove(1); list.forceLayout() }],
        ["list remove current", () => { }, () => { lm.remove(0); list.forceLayout() }],
        ["list delegate", () => { list.model = 1 }, () => { list.delegate = null }],
        ["repeater", () => { rep.model = 1 }, () => { rep.model = 0 }],
        ["grid", () => { grid.model = 1 }, () => { grid.model = 0 }],
        ["path", () => { pv.model = 1 }, () => { pv.model = 0 }],
        ["instantiator", () => { inst.active = true }, () => { inst.active = false }],
        ["loader", () => { loader.sourceComponent = c }, () => { loader.sourceComponent = null }],
        ["destroy", () => { made = c.createObject(win.contentItem) }, () => { made.destroy() }],
    ]
    property int n: 0
    Timer { interval: 90; repeat: true; running: true; onTriggered: {
        const k = win.n >> 1; if (k === steps.length) { quiet = true; return Qt.quit() }
        const s = win.steps[k]; quiet = !(win.n & 1)
        if (win.n & 1) { console.log(s[0]) } s[1 + (win.n & 1)](); if (win.n & 1) console.log("   -"); win.n++
    } }
}
