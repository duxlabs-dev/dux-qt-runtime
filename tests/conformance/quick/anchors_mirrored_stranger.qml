import QtQuick

// A mirrored fill whose target moves away keeps its place.
Item {
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    width: 200; height: 100

    Item { id: elsewhere; width: 10; height: 10 }
    Item { id: target; x: 20; width: 50; height: 20 }
    Item { id: left; anchors.fill: target; anchors.leftMargin: 10 }
    Item { id: right; anchors.fill: target; anchors.rightMargin: 10; anchors.topMargin: 3 }

    function box(i) { return [i.x, i.y, i.width, i.height].join(" ") }
    function told() { console.log(box(left), "|", box(right)) }
    Component.onCompleted: {
        told();
        target.parent = elsewhere;
        told();
        for (const width of [51, 52, 53]) {
            target.width = width;
            told();
        }
        Qt.quit();
    }
}
