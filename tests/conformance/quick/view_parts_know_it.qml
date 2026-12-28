import QtQuick
Window {
    id: w; width: 300; height: 300; visible: true
    function log(...a) { console.log(...a) }
    component P: Rectangle { property string what; width: 9; height: 9; readonly property var v: ListView.view; readonly property var g: GridView.view; onVChanged: console.log(what, "list", v?.objectName); onGChanged: console.log(what, "grid", g?.objectName); readonly property bool cur: ListView.isCurrentItem || GridView.isCurrentItem; onCurChanged: console.log(what, "current", cur)
        Component.onCompleted: console.log(what, "made", v?.objectName, g?.objectName, cur) }
    ListView { id: a; objectName: "a"; width: 60; height: 60; model: 2; currentIndex: 1; header: P { what: "a header" } footer: P { what: "a footer" } highlight: P { what: "a highlight" } delegate: P { what: "a row " + index } }
    GridView { id: b; objectName: "b"; width: 60; height: 60; model: 2; currentIndex: 1; header: P { what: "b header" } footer: P { what: "b footer" } highlight: P { what: "b highlight" } delegate: P { what: "b row " + index } }
    PathView { id: c; objectName: "c"; width: 60; height: 60; model: 2; path: Path { startX: 0; startY: 0; PathLine { x: 50; y: 50 } } preferredHighlightBegin: 0; preferredHighlightEnd: 0; highlight: Item { readonly property var v: PathView.view; onVChanged: console.log("c highlight", v?.objectName); Component.onCompleted: console.log("c highlight made", v?.objectName) } delegate: Item { } }
    Timer { interval: 200; running: true; repeat: true; property int n: 0; onTriggered: { console.log("--"); if (n++ == 0) { a.currentIndex = 0; b.currentIndex = 0 } else { console.log(a.highlightItem?.v?.objectName, b.highlightItem?.g?.objectName, a.headerItem?.v?.objectName, a.footerItem?.v?.objectName, b.headerItem?.g?.objectName, c.highlightItem?.v?.objectName); Qt.quit() } } }
}
