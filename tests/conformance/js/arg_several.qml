import QtQuick
Item { Component.onCompleted: { for (const f of ["a", "%1", "%1 %2", "%2 %1", "%1 %1", "%1 %3", "%3", "%L1 %2"]) for (const a of [[1], [1, 2], ["%2", "x"], [1, 2, 3], [true, 1.5], ["a", null], [undefined, "b"], [[1], {}]]) { let x; try { x = f.arg(...a) } catch (e) { x = "! " + e } console.log(f, a.length, x) } Qt.quit() } }
