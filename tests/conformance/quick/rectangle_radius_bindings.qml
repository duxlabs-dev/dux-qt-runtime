import QtQuick

Item {
    Rectangle {
        id: a
        property bool last: true
        radius: 4
        topLeftRadius: last ? 4 : 16; topRightRadius: topLeftRadius
        bottomLeftRadius: last ? 16 : 4; bottomRightRadius: bottomLeftRadius
    }
    Rectangle { id: b; radius: a.radius; bottomLeftRadius: a.bottomLeftRadius; antialiasing: a.x > 0 }
    function show(r) { console.log(r.topLeftRadius, r.topRightRadius, r.bottomLeftRadius, r.bottomRightRadius, r.antialiasing) }
    Component.onCompleted: {
        show(a); show(b)
        a.last = false
        show(a); show(b)
        a.radius = 5
        show(a); show(b)
        Qt.quit()
    }
}
