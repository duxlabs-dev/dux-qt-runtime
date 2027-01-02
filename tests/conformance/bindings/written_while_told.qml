import QtQuick
import "written_while_told"
// Properties written while they, or one they depend on, are told of: by what a singleton gives, by a reset, by a count.
Item {
    id: r
    property int source: 1
    property int size: 50
    property bool go: false
    property int n: 1
    property int k: 1
    property int counted: go ? ++r.n : 0
    property int twice: { if (go) r.k += 2; return 4 }
    component Sized: Item { implicitWidth: 10; implicitHeight: 11; width: r.size; height: r.size }

    // The singleton's binding is told of within that of x, and x is written there.
    Item { id: outer; x: r.source; width: Store.n; onXChanged: if (x === 2) Store.n = 2; onWidthChanged: if (width === 2) x = 9 }
    Item { id: own; width: Store.n; onWidthChanged: if (width === 5) width = 7 }
    Sized { id: reset; onWidthChanged: if (width > 100) width = undefined; onHeightChanged: if (height > 100) height = undefined }
    Sized { id: both; onWidthChanged: if (width > 100) { width = undefined; width = 9 } }

    Component.onCompleted: {
        source = 2; source = 3; console.log(outer.x)
        Store.n = 5; console.log(own.width); Store.n = 6; console.log(own.width)
        for (const s of [200, 60]) { size = s; console.log(reset.width, reset.height, both.width); reset.implicitWidth++; console.log(reset.width) }
        reset.width = undefined; size = 70; console.log(reset.width, reset.height)
        go = true; console.log(n, counted, k); n = 10; console.log(n, counted)
        Qt.quit()
    }
}
