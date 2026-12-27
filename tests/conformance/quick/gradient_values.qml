import QtQuick
Item { id: root
    property var v: "NightFade"
    Rectangle { id: r; gradient: root.v }
    Component.onCompleted: { for (const x of ["NightFade", 3, 3.5, true, [1], {}, null, undefined, "WarmFlame", 9999, r]) { try { r.gradient = x } catch (e) { console.log(e) } console.log(x === r ? "r" : x, r.gradient === r) } root.v = [2]; Qt.quit() }
}
