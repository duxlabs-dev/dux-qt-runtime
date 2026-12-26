import QtQuick

// When Qt tells of an anchor to an item that is no parent or sibling, and what the item's box is then.
Item {
    id: root

    Item { id: a; width: 10; height: 10; Item { id: stranger; x: 3; width: 5; height: 5 } }
    Item { id: b; width: 100; height: 40 }
    Item { id: fill; width: 1; height: 2; anchors.fill: stranger }
    Item { id: center; width: 1; height: 2; anchors.centerIn: stranger }
    Item { id: edge; width: 1; height: 2; anchors.left: stranger.right }
    Item { id: self; width: 1; height: 2 }
    Item { id: moved; width: 1; height: 2; anchors.left: b.right; anchors.top: b.top }
    Item { id: movedFill; width: 1; height: 2; anchors.fill: b }
    Item { id: movedCenter; width: 1; height: 2; anchors.centerIn: b }

    function box(i) {
        return [i.x, i.y, i.width, i.height].join(" ");
    }

    Component.onCompleted: {
        console.log(box(fill), "|", box(center), "|", box(edge));
        console.log(fill.anchors.fill === stranger, center.anchors.centerIn === stranger, edge.anchors.left === stranger.right);
        stranger.width = 7;
        console.log(box(fill), "|", box(center), "|", box(edge));
        fill.parent = center.parent = edge.parent = a;
        console.log(box(fill), "|", box(center), "|", box(edge));
        stranger.width = 9;
        console.log(box(fill), "|", box(center), "|", box(edge));
        console.log("self fill"); self.anchors.fill = self;
        console.log("self center"); self.anchors.centerIn = self;
        console.log("self edge"); self.anchors.left = self.right;
        console.log(box(moved), "|", box(movedFill), "|", box(movedCenter));
        console.log("move edges"); moved.parent = a;
        console.log("move fill"); movedFill.parent = a;
        console.log("move center"); movedCenter.parent = a;
        console.log("resize"); b.width = 200;
        console.log(box(moved), "|", box(movedFill), "|", box(movedCenter));
        b.x = 30;
        console.log(box(moved), "|", box(movedFill), "|", box(movedCenter));
        console.log("late fill"); movedFill.anchors.fill = root;
        console.log("late center"); movedCenter.anchors.centerIn = root;
        console.log("late edge"); moved.anchors.right = root.right;
        console.log(box(moved), "|", box(movedFill), "|", box(movedCenter));
        console.log(movedFill.anchors.fill === b, movedCenter.anchors.centerIn === b);
        Qt.quit();
    }
}
