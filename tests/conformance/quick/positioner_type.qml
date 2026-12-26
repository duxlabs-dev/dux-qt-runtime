import QtQuick

Item {
    id: root
    property Positioner p: Row { id: row; padding: 3; Item { width: 5; height: 6; Positioner.onIndexChanged: console.log("i") } }
    property Positioner none
    function f(x: Positioner) : real { return x.spacing; }
    Component.onCompleted: {
        console.log(p === row, p.spacing, p.topPadding, p.padding, p.implicitWidth, p.implicitHeight, p.populate, p.move, p.add);
        p.spacing = 4;
        console.log(row.spacing, f(p), none, typeof p.forceLayout, p.forceLayout(), p instanceof Positioner, root instanceof Positioner);
        console.log(row.children[0].Positioner.index);
        p = grid;
        console.log(p.spacing, p);
        try { p = root; } catch (e) { console.log("no Item"); }
        Qt.quit();
    }
    Grid { id: grid; spacing: 8; objectName: "g" }
    Connections { target: root.p; function onSpacingChanged() { console.log("spacing"); } function onPositioningComplete() { console.log("complete"); } }
}
