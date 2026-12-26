import QtQuick

Window {
    id: w
    visible: true
    width: 200
    height: 100
    SafeArea.additionalMargins.left: 30
    SafeArea.additionalMargins.top: 8

    property var input: ["wait 50", "call one", "wait 50", "call two", "wait 50", "call three", "wait 50"]

    function show(n) {
        for (const o of [w, w.contentItem, around, inner, wide, moved, small, turned, over, under, all]) {
            const m = o.SafeArea.margins;
            console.log(n, o.objectName, m.left, m.top, m.right, m.bottom);
        }
    }
    function one() {
        show("one");
        around.SafeArea.additionalMargins.top = 20;
        between.x = 5;
    }
    function two() {
        show("two");
        inner.x = 45;
        inner.y = 10;
        w.SafeArea.additionalMargins.left = 0;
        around.SafeArea.additionalMargins.left = -4;
        console.log("negative", around.SafeArea.additionalMargins.left);
    }
    function three() { show("three"); }

    Item {
        id: around
        objectName: "around"
        width: 50
        height: 50
        SafeArea.additionalMargins { top: 5; left: 7; right: 4 }

        Item { id: inner; objectName: "inner"; x: 40; width: 100; height: 100 }
    }
    Item { id: wide; objectName: "wide"; x: -20; width: 300; height: 300 }
    Item {
        id: between
        x: 3
        y: 2
        width: 100
        height: 100

        Item { id: moved; objectName: "moved"; x: 3; width: 10; height: 10 }
    }
    Item { id: small; objectName: "small"; width: 100; height: 100; scale: 0.5; transformOrigin: Item.TopLeft }
    Item { id: turned; objectName: "turned"; width: 100; height: 100; rotation: 90 }
    Item {
        id: over
        objectName: "over"
        width: 50
        height: 50
        SafeArea.additionalMargins { top: 20; right: 4; bottom: 45; left: 30 }

        Item { id: under; objectName: "under"; x: 2; y: 2; width: 10; height: 10; Item { id: all; objectName: "all"; anchors.fill: parent } }
    }
}
