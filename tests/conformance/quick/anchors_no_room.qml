import QtQuick

Item {
    id: root
    width: -32; height: -20
    component Probe: Item {
        property string name
        onWidthChanged: console.log(name, "width", width)
        onHeightChanged: console.log(name, "height", height)
    }
    Probe { id: a; name: "sides"; anchors { left: parent.left; right: parent.right; leftMargin: 12; rightMargin: 76 } }
    Probe { id: b; name: "fill"; anchors.fill: parent }
    Probe { id: c; name: "fill margins"; anchors { fill: parent; margins: 5 } }
    Probe { id: d; name: "top bottom"; anchors { top: parent.top; bottom: parent.bottom } }
    Probe { id: e; name: "left center"; anchors { left: parent.left; horizontalCenter: parent.horizontalCenter } }
    Column { id: f; anchors { left: parent.left; right: parent.right } Rectangle { width: parent.width; height: 7 } }
    Column { id: g; anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter } Text { text: "word"; width: parent.width; wrapMode: Text.WordWrap } }
    Text { id: h; text: "word"; anchors { left: parent.left; right: parent.right } }
    function told() {
        return [a, b, c, d, e, f, g, h].map(i => i.width + "x" + (i.height > 0 && i === h || i === g ? i.height > 0 : i.height)).join(" ")
    }
    Component.onCompleted: {
        console.log(told(), f.implicitHeight, g.implicitHeight > 0)
        width = 100
        height = 50
        console.log(told(), f.implicitHeight, g.implicitHeight > 0)
        width = -5
        height = -7
        console.log(told(), f.implicitHeight, g.implicitHeight > 0)
        Qt.quit()
    }
}
