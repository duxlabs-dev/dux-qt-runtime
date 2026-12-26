// Points, sizes and rects that are nearly equal are the same; the rest is not.
import QtQuick
Item { id: r
 property rect rc
 property point p
 property size s
 property vector2d v2
 property vector3d v3
 property vector4d v4
 property quaternion q
 property matrix4x4 m
 property color c
 property real x1
 property date d
 property string log
 onRcChanged: log += " rc"
 onPChanged: log += " p"
 onSChanged: log += " s"
 onV2Changed: log += " v2"
 onV3Changed: log += " v3"
 onV4Changed: log += " v4"
 onQChanged: log += " q"
 onMChanged: log += " m"
 onCChanged: log += " c" + c
 onX1Changed: log += " x1"
 onDChanged: log += " d"
 function go(n) { log = ""; rc = Qt.rect(n, 1, 2, 3); p = Qt.point(n, 2); s = Qt.size(n, 1); v2 = Qt.vector2d(n, 1); v3 = Qt.vector3d(n, 1, 1); v4 = Qt.vector4d(n, 1, 1, 1); q = Qt.quaternion(n, 1, 1, 1); m = Qt.matrix4x4(n, 1,1,1,1,1,1,1,1,1,1,1,1,1,1,1); x1 = n; d = new Date(n); console.log(n, log) }
 Component.onCompleted: {
  for (const n of [1, 1, 1 + 1e-13, 1 + 1e-11, 1 + 1e-6, 1 + 1e-4, 0, 1e-13, 1e-11, 1e-6, 0, -0, NaN, NaN, Infinity, Infinity, -Infinity, 1e300, 1e300 * (1 + 1e-13)]) go(n)
  Qt.quit() }
}
