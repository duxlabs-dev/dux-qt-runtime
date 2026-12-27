import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    id: root
    width: 300; height: 300; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    RowLayout { id: a; width: 200; B { Layout.fillWidth: true } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2; Layout.maximumWidth: 40 } }
    RowLayout { id: b; width: 200; B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 0 } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2; Layout.maximumWidth: 40 } }
    RowLayout { id: c; width: 200; B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 1 } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2; Layout.maximumWidth: 40 } }
    RowLayout { id: d; width: 200; B { Layout.fillWidth: true } B { Layout.horizontalStretchFactor: 2 } }
    RowLayout { id: e; width: 200; B { Layout.fillWidth: true } B { Layout.horizontalStretchFactor: 0 } }
    RowLayout { id: f; width: 200; B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 1 } B { Layout.horizontalStretchFactor: 1 } }
    RowLayout { id: g; width: 200; B { Layout.minimumWidth: 60; Layout.maximumWidth: 40 } B {} }
    RowLayout { id: h; width: 200; B { Layout.minimumWidth: 60; Layout.maximumWidth: 40; Layout.fillWidth: true } B {} }
    RowLayout { id: i; B { Layout.minimumWidth: 60; Layout.maximumWidth: 40; Layout.fillWidth: true } B {} }
    RowLayout { id: j; B { Layout.minimumWidth: 60; Layout.maximumWidth: 40; Layout.preferredWidth: 100 } B {} }
    ColumnLayout { id: k; width: 150; B { id: k1; Layout.maximumWidth: 40; Layout.fillWidth: true } B {} }
    ColumnLayout { id: l; width: 150; B { Layout.maximumWidth: 40; Layout.minimumWidth: 60; Layout.fillWidth: true } B {} }
    ColumnLayout { id: m; width: 150; B { Layout.maximumWidth: 40; Layout.minimumWidth: 60; } B {} }
    RowLayout { id: n; width: 200; B { Layout.fillWidth: true; Layout.minimumWidth: 80; Layout.preferredWidth: 30; } B { Layout.fillWidth: true } }
    RowLayout { id: o; width: 200; B { implicitWidth: 100; Layout.fillWidth: true; Layout.minimumWidth: 60; Layout.maximumWidth: 40 } B { Layout.fillWidth: true } }
    function show(t) {
        const all = { a, b, c, d, e, f, g, h, i, j, k, l, m, n, o }
        for (const n in all) console.log(t, n, all[n].implicitWidth, Array.from(all[n].children).map(x => [x.x, x.y, x.width, x.height].join(",")).join(" | "))
    }
    property int at: 0
    Timer { interval: 100; running: true; repeat: true
        onTriggered: {
            if (at === 0) { show(0); k1.Layout.minimumWidth = 60 }
            if (at === 1) { show(1); Qt.quit() }
            at++
        }
    }
}
