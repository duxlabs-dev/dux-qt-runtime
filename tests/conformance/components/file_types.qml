import QtQuick
import "file_types"

// The root of a file whose name starts with a capital is a class of its own, whatever it declares.
Item {
    id: top
    Bare { id: a }
    Bare { id: b; property int more }
    OfBare { id: c }
    component Part: Item { }
    Part { id: d }
    Part { id: e; property int more }
    // The numbers are given out in another order.
    function name(o) { return String(o).replace(/_\d+/g, "_N").replace(/\(.*/, "") }
    Component.onCompleted: {
        console.log([a, b, c, d, e, top].map(name).join(" "))
        for (const file of ["Bare", "Bound", "Named", "Holding", "Counting", "OfBare", "small", "smallOfBare", "Plain"])
            console.log(file, name(Qt.createComponent("file_types/" + file + ".qml").createObject(null)))
        // Warnings go by the same names.
        for (const file of ["Looping", "Widening", "OfLooping", "loopingSmall"]) {
            console.log(file)
            Qt.createComponent("file_types/" + file + ".qml").createObject(null)
        }
        Qt.quit()
    }
}
