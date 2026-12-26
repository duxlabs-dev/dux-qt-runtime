import QtQuick

// Who is being told of an item's place or size isn't told again when it changes that itself, and that is no loop.
Item {
    Item { id: it }
    component Reader: QtObject {
        required property string name
        property var seen: it[name]
        property bool on: false
        property int times: 0
        onSeenChanged: if (on && ++times < 3) it[name]++
        function go() {
            on = true;
            it[name] = 10;
            console.log(name, seen, it[name], times);
            it[name] = 20;
            console.log(name, seen, it[name], times);
        }
    }
    Repeater {
        id: all
        model: ["x", "y", "width", "height", "z", "implicitWidth", "implicitHeight", "scale", "rotation", "baselineOffset"]
        Item {
            required property string modelData
            property Reader reader: Reader { name: modelData }
        }
    }
    // Two that lead to one another through different properties are a loop still.
    Item { id: two }
    QtObject { id: a; property real w: two.width; onWChanged: if (w > 0 && w < 9) two.height = w + 1 }
    QtObject { id: b; property real h: two.height; onHChanged: if (h > 0 && h < 9) two.width = h + 1 }
    Component.onCompleted: {
        for (let i = 0; i < all.count; ++i)
            all.itemAt(i).reader.go();
        two.width = 1;
        console.log(a.w, two.width, b.h, two.height);
        Qt.quit();
    }
}
