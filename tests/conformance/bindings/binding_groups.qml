import QtQuick
Item {
    id: root
    property int n: 1
    property bool on: true
    property QtObject who: i
    Item { id: i; property int p: 1; width: root.n * 10; onWidthChanged: { console.log("w", width) } }
    Rectangle { id: t; border.width: root.n + 10; anchors.leftMargin: 4 }
    Binding { id: g; when: root.on; i.width: 5; t.border.width: root.n * 3; t.anchors.leftMargin: 8; t.border.pixelAligned: false }
    Binding { id: h; target: i; property: "height"; value: i.height + 1; when: false }
    Component.onCompleted: {
        console.log("done", i.width, i.p, t.border.width, t.anchors.leftMargin, t.border.pixelAligned)
        n = 2
        console.log("n2", i.width, t.border.width)
        on = false
        console.log("off", i.width, t.border.width, t.anchors.leftMargin, t.border.pixelAligned)
        n = 3
        console.log("n3", i.width, t.border.width)
        on = true
        console.log("on", i.width, t.border.width, t.anchors.leftMargin, t.border.pixelAligned)
        i.width = 50
        n = 4
        console.log("n4", i.width, t.border.width)
        on = false
        console.log("off", i.width, t.border.width)
        g.destroy()
        Qt.quit()
    }
}
