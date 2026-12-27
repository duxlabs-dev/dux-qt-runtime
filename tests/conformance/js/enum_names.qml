import QtQuick
Item {
    id: root
    property var s: ({})
    Image { id: i; fillMode: root.s.x }
    Flickable { boundsBehavior: root.s.x; flickableDirection: root.s.x }
    ListView { orientation: root.s.x; snapMode: root.s.x }
    TextEdit { textFormat: root.s.x; wrapMode: root.s.x }
    Text { elide: root.s.x; textFormat: root.s.x; styleColor: root.s.x }
    Rectangle { id: r; gradient: Gradient { orientation: root.s.x } }
    MouseArea { cursorShape: root.s.x; acceptedButtons: root.s.x }
    NumberAnimation { id: n; easing.type: root.s.x; loops: root.s.x; duration: root.s.x }
    property var fails: [
        () => { i.fillMode = undefined }, () => { r.parent = n }, () => { i.fillMode = "x" }, () => { i.fillMode = null }, () => { i.fillMode = {} },
        () => { n.easing.type = "Nope" }, () => { r.border = 3 }, () => { r.color = {}; return r.color }, () => { r.width = i; return r.width }, () => { i.source = i }, () => { r.visible = {}; return r.visible },
        () => { r.data = 3; return r.data.length }, () => { r.children = [n]; return r.children.length }, () => { r.transform = r; return r.transform.length }, () => { i.sourceSize = 3; return i.sourceSize }, () => { r.implicitWidth = "x"; return r.implicitWidth }]
    Component.onCompleted: { for (const f of fails) try { console.log("fine", f()) } catch (e) { console.log(e) } Qt.quit() }
}
