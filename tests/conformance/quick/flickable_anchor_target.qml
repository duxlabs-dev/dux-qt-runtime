import QtQuick

// A Flickable's own lists don't hide what it has from Item: its anchor lines, childrenRect and visibleChildren.
Item {
    width: 300
    height: 200

    Flickable {
        id: view
        x: 20
        y: 10
        width: 50
        height: 40
        contentWidth: 100
        Rectangle { id: inner; width: 30; height: 20 }
    }
    Rectangle { id: right; anchors.left: view.right; anchors.top: view.verticalCenter; width: 10; height: 10 }
    Rectangle { id: below; anchors.top: view.bottom; anchors.right: view.horizontalCenter; width: 10; height: 10 }

    Component.onCompleted: {
        console.log(right.x, right.y, below.x, below.y);
        console.log(view.children.length, view.visibleChildren.length, view.flickableChildren.length);
        console.log(view.childrenRect.width, view.childrenRect.height, view.transformOriginPoint.x);
        Qt.quit();
    }
}
