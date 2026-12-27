import QtQuick
import QtQuick.Layouts
Item {
    id: root
    width: 300; height: 300
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10; Layout.fillWidth: true }
    component Both: RowLayout { B {} B { Layout.leftMargin: 6 } }
    Both { id: a; objectName: "alone hidden sized"; visible: false; width: 100; height: 50 }
    Both { id: b; objectName: "alone hidden"; visible: false }
    Item { visible: false
        Both { id: c; objectName: "in hidden sized"; width: 100; height: 50 }
        Both { id: d; objectName: "in hidden" }
        Both { id: d2; objectName: "in hidden width"; width: 100 }
    }
    ColumnLayout {
        Both { id: e; objectName: "nested hidden sized"; visible: false; width: 100; height: 50 }
        Both { id: f; objectName: "nested hidden"; visible: false }
        Both { id: g; objectName: "nested sized"; width: 100; height: 50 }
        Both { id: g2; objectName: "nested hidden width"; visible: false; width: 100 }
    }
    ColumnLayout { visible: false
        Both { id: h; objectName: "nested in hidden sized"; width: 100; height: 50 }
        Both { id: i; objectName: "nested in hidden" }
    }
    StackLayout {
        currentIndex: 2
        Both { id: j; objectName: "page sized"; width: 100; height: 50 }
        Both { id: k; objectName: "page" }
        Item { }
    }
    function dump(n) {
        console.log("-", n)
        for (const l of [a, b, c, d, d2, e, f, g, g2, h, i, j, k]) {
            const [x, y] = l.children
            console.log(l.objectName, l.width, l.height, "|", x.x, x.y, x.width, x.height, "|", y.x, y.y, y.width, y.height)
        }
    }
    Component.onCompleted: dump("completed")
    Timer { interval: 60; running: true; onTriggered: { root.dump("later"); for (const l of [a, b, c, d, e, f, g, h, i, j, k]) l.width = 140; root.dump("wider"); again.start() } }
    Timer { id: again; interval: 60; onTriggered: { root.dump("wider later"); for (const l of [a, b, c, d, e, f, g, h, i, j, k]) l.children[1].implicitWidth = 50; third.start() } }
    Timer { id: third; interval: 60; onTriggered: { root.dump("larger child"); for (const l of [a, b, e, f, g2]) l.visible = true; root.dump("shown"); last.start() } }
    Timer { id: last; interval: 60; onTriggered: { root.dump("shown later"); Qt.quit() } }
}
