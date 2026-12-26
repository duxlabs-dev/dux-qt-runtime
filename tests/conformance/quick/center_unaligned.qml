import QtQuick

// Without alignWhenCentered only the item's own half stays a fraction, the middle of its target does not.
Item {
    id: r
    width: 101; height: 53
    component B: Item { width: 21; height: 9; anchors.alignWhenCentered: false }
    B { anchors.centerIn: parent }
    B { anchors.centerIn: parent; anchors.horizontalCenterOffset: 0.25 }
    B { anchors.verticalCenter: parent.verticalCenter }
    B { anchors.horizontalCenter: parent.horizontalCenter }
    B { anchors.horizontalCenter: parent.horizontalCenter; anchors.verticalCenter: parent.verticalCenter }
    B { anchors.left: parent.horizontalCenter; anchors.top: parent.verticalCenter }
    B { width: 20; height: 8; anchors.centerIn: parent }
    B { anchors.alignWhenCentered: true; anchors.centerIn: parent }
    function say() { console.log(r.children.map(c => c.x + "," + c.y).join(" ")) }
    Component.onCompleted: {
        say()
        width = 104; height = 56
        say()
        width = 100.5; height = 54.5
        say()
        Qt.quit()
    }
}
