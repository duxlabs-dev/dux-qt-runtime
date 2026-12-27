import QtQuick
import "destroy_refused_kinds"

// Which objects `destroy()` refuses, and that they stay.
Window { id: win; width: 100; height: 100; visible: true
    property var made
    property var inc
    property int its: 0
    function attempt(what, o) { try { o.destroy(); console.log("  ", what, "ok") } catch (e) { console.log("  ", what, e.message) } }
    component Told: Item { property string name; Component.onCompleted: { win.its++; attempt(name + " in completed", this) } Component.onDestruction: if (name !== "it") attempt(name + " in end", this) }
    Component { id: c; Told { name: "it" } }
    Component { id: cw; Window { Item { Component.onCompleted: attempt("window child", this) } } }
    ListView { id: list; anchors.fill: parent; model: 1; delegate: c; header: c; footer: c; highlight: c; section.property: "modelData"; section.delegate: c }
    Loader { id: l; sourceComponent: c }
    Loader { id: l2; source: "destroy_refused_kinds/Lone.qml" }
    Item { id: child }
    // The section's comes with the first frame.
    Timer { id: ready; interval: 20; repeat: true; running: true; onTriggered: {
        if (win.its < 6) return
        ready.stop()
        attempt("root", win)
        attempt("header", list.headerItem); attempt("footer", list.footerItem); attempt("highlight", list.highlightItem); attempt("current", list.currentItem); attempt("content", list.contentItem)
        attempt("loaded", l.item); attempt("source", l2.item); attempt("win content", win.contentItem)
        inc = c.incubateObject(win.contentItem, { name: "inc" }, Qt.Synchronous); attempt("incubated", inc.object)
        inc = c.incubateObject(win.contentItem, { name: "inc2" }); inc.forceCompletion(); attempt("incubated2", inc.object)
        made = Qt.createQmlObject("import QtQuick; Item { Component.onCompleted: try { destroy(); console.log('text ok') } catch (e) { console.log('text', e.message) } }", win.contentItem); attempt("text", made)
        attempt("single", Single); attempt("component", c); attempt("created", Qt.createComponent("destroy_refused_kinds/Lone.qml")); attempt("item", child)
        try { l.item.destroy(1000) } catch (e) { console.log("with a delay", e, e instanceof Error, e.name) }
        done.start() } }
    Timer { id: done; interval: 50; onTriggered: { console.log(!!l.item, !!l2.item, !!list.currentItem); Qt.quit() } }
}
