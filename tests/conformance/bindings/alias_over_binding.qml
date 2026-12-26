import QtQuick
import "alias_over_binding"

// A value given to an alias takes the place of the binding its target has, whether that ran or not.
Item {
    id: top
    property int n: 5

    component Outer: Icon {
        property alias deep: inside.tint
        Icon {
            id: inside
            tint: "red"
        }
    }

    Icon {
        id: literal
        tint: "white"
        size: 20
        label: "given"
        wide: 7
    }
    Icon {
        id: bound
        tint: top.n > 5 ? "blue" : "yellow"
        size: top.n
        label: "n" + top.n
        wide: top.n
    }
    Icon {
        id: none
    }
    Outer {
        id: outer
        deep: "orange"
    }
    Repeater {
        id: rows
        model: 2
        Icon {
            tint: "pink"
            size: 30 + index
        }
    }

    function show(what) {
        for (const i of [literal, bound, none, rows.itemAt(0), rows.itemAt(1)])
            console.log(what, i.tint, i.size, i.label, i.wide);
        console.log(what, outer.deep, outer.tint);
    }

    Component.onCompleted: {
        show("first");
        for (const i of [literal, bound, none, rows.itemAt(0)]) {
            i.base = "black";
            i.step = 3;
        }
        n = 6;
        show("after");
        Qt.quit();
    }
}
