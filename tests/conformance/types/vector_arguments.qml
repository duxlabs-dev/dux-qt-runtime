import QtQuick
Item { id: r
 readonly property var args: ({ undef: undefined, nul: null, bool: true, num: 2, text: "3", bad: "x", csv: "1,2,3", empty: [], one: [2], three: [1, 2, 3], two: [1, 2], four: [1, 2, 3, 4], xy: ({ x: 1, y: 2 }), xyz: ({ x: 1, y: 2, z: 3 }), obj: ({}), date: new Date(5), point: Qt.point(1, 2), size: Qt.size(1, 2), rect: Qt.rect(1, 2, 3, 4), color: Qt.rgba(1, 0.5, 0.25, 1), v2: Qt.vector2d(1, 2), v3: Qt.vector3d(1, 2, 3), v4: Qt.vector4d(1, 2, 3, 4), quat: Qt.quaternion(1, 2, 3, 4), mat: Qt.matrix4x4(), font: Qt.font({ bold: true }), func: x => x })
 function t(n, v, m, a) { let x; try { x = v[m](...a) } catch (e) { x = "! " + e } console.log(n, m, x) }
 Component.onCompleted: {
  for (const k in args) for (const m of ["times", "plus", "dotProduct", "fuzzyEquals"]) t("v3 " + k, Qt.vector3d(3, 4, 5), m, [args[k]])
  for (const k in args) for (const m of ["times", "plus"]) { t("v2 " + k, Qt.vector2d(3, 4), m, [args[k]]); t("v4 " + k, Qt.vector4d(3, 4, 5, 6), m, [args[k]]) }
  for (const k in args) { t("q " + k, Qt.quaternion(1, 2, 3, 4), "times", [args[k]]); t("m " + k, Qt.matrix4x4(), "times", [args[k]]); t("cross " + k, Qt.vector3d(3, 4, 5), "crossProduct", [args[k]]); t("mp " + k, Qt.matrix4x4(), "plus", [args[k]]) }
  t("none", Qt.vector3d(3, 4, 5), "times", []); t("none", Qt.vector3d(3, 4, 5), "plus", []); t("two", Qt.vector3d(3, 4, 5), "times", [1, 2]); t("two", Qt.vector3d(3, 4, 5), "length", [1])
  Qt.quit() }
}
