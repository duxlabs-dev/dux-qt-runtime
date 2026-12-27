import QtQuick
import QtQuick.Layouts

// Fractional sizes that are set stay what they are in cells of whole pixels, and a nested layout without content has
// its own size.
Window {
    id: root
    width: 300; height: 400; visible: true
    component Case: Item {
        id: at
        property real of
        width: 101.5; height: 30.5
        function tell() {
            let s = of + ":"
            for (const l of children) for (const c of l.children) s += " " + [c.x, c.y, c.width, c.height].join(",")
            console.log(s)
        }
        RowLayout { anchors.fill: parent; spacing: 3
            Item { Layout.fillWidth: true }
            Item { width: at.of; height: at.of / 2 }
            Item { implicitWidth: at.of; implicitHeight: at.of / 2 }
            Item { Layout.preferredWidth: at.of; Layout.preferredHeight: at.of / 2 }
        }
        ColumnLayout { spacing: 2
            Item { width: at.of; height: at.of / 2 }
            Item { implicitWidth: at.of; implicitHeight: at.of / 2; Layout.fillWidth: true }
        }
        RowLayout { y: 20; width: 100; spacing: 0
            Item { width: at.of; height: at.of / 2; Layout.fillWidth: true }
            Item { width: at.of; height: at.of / 2; Layout.alignment: Qt.AlignRight | Qt.AlignBottom }
            Item { width: at.of; height: 14; Layout.margins: 1.25 }
        }
        RowLayout { width: 90; spacing: 1.5; layoutDirection: Qt.RightToLeft
            Item { width: at.of; height: 4 }
            Item { implicitWidth: 3; Layout.minimumWidth: at.of; height: at.of }
            Item { implicitWidth: 30; Layout.maximumWidth: 12; Layout.fillWidth: true; height: 3 }
            Item { implicitWidth: 3; Layout.fillWidth: true; Layout.minimumWidth: at.of; Layout.maximumWidth: 25; height: at.of }
            Item { Layout.fillWidth: true; height: 3; Layout.leftMargin: 0.3 }
        }
    }
    Repeater { id: r; model: [19.625, 19.4, 7.5, 0.4]; Case { required property real modelData; of: modelData } }
    // Its own height, and what it gives when the layout is asked again.
    component Bare: RowLayout { height: 30; Repeater { model: 2; Item { Layout.fillWidth: true; Layout.fillHeight: true } } }
    ColumnLayout { id: outer; width: 200
        Bare { id: a }
        Bare { id: b; Layout.fillHeight: false }
        Bare { id: c; Item { id: grow } }
        RowLayout { id: d; height: 12; width: 40; Layout.fillWidth: false }
        GridLayout { id: e; height: 9; columns: 2 }
    }
    RowLayout { id: side; x: 100; height: 90
        ColumnLayout { id: f; width: 33 }
        StackLayout { id: g; width: 21; height: 8 }
        Item { id: h; width: 14; height: 5 }
    }
    function tell(s) { console.log(s, outer.implicitHeight, side.implicitWidth); for (const o of [a, b, c, d, e, f, g, h]) console.log(" ", o.x, o.y, o.width, o.height, o.implicitWidth, o.implicitHeight) }
    Timer { interval: 50; running: true; onTriggered: { for (let n = 0; n < r.count; n++) r.itemAt(n).tell(); root.tell("first"); a.height = 44; grow.implicitHeight = 17; f.width = 50; h.width = 19; h.height = 7 } }
    Timer { interval: 120; running: true; onTriggered: { root.tell("then"); outer.height = 300; grow.implicitHeight = 0; side.width = 200 } }
    Timer { interval: 200; running: true; onTriggered: { root.tell("last"); Qt.quit() } }
}
