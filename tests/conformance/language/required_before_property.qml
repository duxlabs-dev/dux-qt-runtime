import QtQuick

// `required x` before the property it is about.
Item {
    component A: Item {
        required q
        property int q: 3
        required width
        Component.onCompleted: console.log("A", q, width)
    }
    component B: A {
        required height
        required q
        property string s: "s"
        required s
        Component.onCompleted: console.log("B", q, s, height)
    }
    A { q: 1; width: 2 }
    B { q: 4; width: 3; height: 5; s: "k" }
    Component { id: make; B { q: 4 } }
    Component.onCompleted: {
        console.log(make.createObject(null, { s: "x", width: 1 }))
        Qt.quit()
    }
}
