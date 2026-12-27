import QtQuick
import QtQuick.Layouts

// How an item over several columns widens them: as a layout of its width would, but fixed ones only to its minimum.
Item {
    id: root
    component G: GridLayout { id: g; property string n; property real a; property real b; property real w; property real m: 0; property real am: 0; property bool fa: true; property bool fb: true; columns: 2; columnSpacing: 4
        Item { implicitWidth: g.a; implicitHeight: 3; Layout.fillWidth: g.fa; Layout.minimumWidth: g.am }
        Item { implicitWidth: g.b; implicitHeight: 3; Layout.fillWidth: g.fb }
        Item { implicitWidth: g.w; implicitHeight: 3; Layout.columnSpan: 2; Layout.fillWidth: true; Layout.minimumWidth: g.m }
        function tell() { let s = n + ": " + implicitWidth + " " + Layout.minimumWidth + " " + Layout.maximumWidth + " |"; for (const w of [undefined, 60, 100, 150, 300]) { width = w; s += " " + children[0].width + "/" + children[1].width + "/" + children[1].x }; console.log(s) }
    }
    G { n: "both"; a: 20; b: 40; w: 120 }
    G { n: "min"; a: 20; b: 40; w: 120; m: 80 }
    G { n: "mina"; a: 20; b: 40; w: 120; m: 80; am: 10 }
    G { n: "fixed a"; a: 20; b: 40; w: 120; fa: false }
    G { n: "fixed a min"; a: 20; b: 40; w: 120; fa: false; m: 80 }
    G { n: "fixed"; a: 20; b: 40; w: 120; fa: false; fb: false; m: 80 }
    G { n: "fixed nomin"; a: 20; b: 40; w: 120; fa: false; fb: false }
    G { n: "zero"; a: 0; b: 40; w: 120 }
    G { n: "zeros"; a: 0; b: 0; w: 120; m: 50 }
    G { n: "small"; a: 20; b: 40; w: 50; m: 30 }
    G { n: "equal"; a: 30; b: 30; w: 121; m: 81 }
    G { n: "none a"; a: 20; b: 40; w: 90; fa: false; fb: false; Item { Layout.columnSpan: 2; implicitWidth: 100; Layout.maximumWidth: 110; Layout.fillWidth: true } }
    Component.onCompleted: { for (let i = 0; i < children.length; i++) children[i].tell(); Qt.quit() }
}
