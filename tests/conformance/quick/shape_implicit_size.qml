import QtQuick
import QtQuick.Shapes
Item {
    id: root
    width: 300; height: 300
    Shape { id: a; onImplicitWidthChanged: console.log("w", implicitWidth, implicitHeight, boundingRect.width.toFixed(2)); onImplicitHeightChanged: console.log("h", implicitWidth, implicitHeight); onBoundingRectChanged: console.log("bounds")
        ShapePath { id: p; strokeWidth: 2; strokeColor: "red"; startX: 0; startY: 0; PathLine { id: l; x: 40; y: 30 } } }
    Shape { id: b; implicitWidth: 100; implicitHeight: 50; ShapePath { id: q; strokeWidth: -1; PathLine { id: m; x: 40; y: 30 } } }
    Shape { id: d; ShapePath { strokeWidth: -1; startX: -50; startY: -50; PathLine { x: -10; y: -20 } } }
    Shape { id: e; ShapePath { id: ep; strokeWidth: -1; PathSvg { id: es; path: "M 0 0 L 10 10" } } }
    function s(o) { return [o.implicitWidth, o.implicitHeight, o.width].map(n => n.toFixed(2)).join(" "); }
    Component.onCompleted: {
        console.log("start", s(a), s(b), s(d), s(e));
        l.x = 60; console.log("line", s(a));
        p.strokeWidth = 6; console.log("stroke", s(a));
        p.strokeColor = "transparent"; console.log("clear", s(a));
        p.fillColor = "blue"; console.log("fill", s(a));
        m.x = 70; console.log("bound", s(b));
        es.path = "M 0 0 L 90 5"; console.log("svg", s(e));
        a.scale = 2; ep.scale = Qt.size(2, 2); console.log("scaled", s(a), s(e));
        Qt.quit();
    }
}
