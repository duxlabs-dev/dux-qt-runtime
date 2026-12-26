import QtQuick

// A point, size or rectangle next to the one that is there is no news, but the property has it then.
Item {
    property rect r: Qt.rect(0, 0, 0, 0)
    onRChanged: console.log("r", r)
    property point p: Qt.point(1, 2)
    onPChanged: console.log("p", p)
    property size s
    property size copy: s
    property real n: 1
    onNChanged: console.log("n", n)
    property vector3d v: Qt.vector3d(1, 2, 3)
    onVChanged: console.log("v", v.x - 1)
    Component.onCompleted: {
        r.y = 1e-22; console.log(r, r.y)
        r = Qt.rect(0, 1e-23, 0, 0); console.log(r)
        p.x = 1 + 1e-14; console.log(p.x, p.x == 1)
        p = Qt.point(1, 2); console.log(p.x)
        s.width = -1 + 1e-15; console.log(s.width, copy.width)
        s.width = 7464960000000000; s.width++; console.log(s.width, copy.width)
        n = 1 + 1e-14
        v.x = 1 + 1e-14
        Qt.quit()
    }
}
