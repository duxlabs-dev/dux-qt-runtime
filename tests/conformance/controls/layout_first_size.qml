import QtQuick
import QtQuick.Layouts

Item {
    id: root
    width: 200; height: 200
    component Toggle: Item {
        id: t
        property string name
        property bool shown: true
        width: parent.width
        height: Math.max(32, (l.item?.implicitHeight ?? 0) + 24)
        onHeightChanged: console.log(name, "height", height)
        Loader {
            id: l
            anchors.fill: parent
            active: t.shown
            sourceComponent: Rectangle {
                implicitHeight: col.implicitHeight
                onImplicitHeightChanged: console.log(t.name, "inner", implicitHeight)
                Column {
                    id: col
                    Rectangle { width: 10; height: 18 }
                }
            }
        }
    }
    component Plain: Item {
        property string name
        property int grown: 20
        width: 10
        height: grown
        onHeightChanged: console.log(name, "height", height)
        Component.onCompleted: { console.log(name, "completed"); grown = 50 }
    }
    component Lay: ColumnLayout {
        property string name
        spacing: 0
        width: 100
        onImplicitHeightChanged: console.log(name, "implicit", implicitHeight)
        Component.onCompleted: console.log(name, "completed", implicitHeight, height)
    }
    Lay { id: a; name: "a"; Toggle { name: "ta" } }
    Lay { id: b; name: "b"; Plain { name: "pb" } }
    Item { visible: false; Lay { id: c; name: "c"; Toggle { name: "tc" } } }
    Lay { id: d; name: "d"; Item { width: 5; implicitHeight: 5 } Toggle { name: "td" } }
    Lay { id: e; name: "e"; Item { width: 5; implicitHeight: 5; Layout.fillWidth: true } Toggle { name: "te"; Layout.fillWidth: true } }
    Timer { running: true; interval: 100; onTriggered: { for (const l of [a, b, c, d, e]) console.log(l.name, l.implicitHeight, l.height, l.children[l.children.length - 1].height); Qt.quit() } }
}
