import QtQuick

Item {
    width: 31
    height: 23
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    Rectangle { id: pane; anchors.fill: parent }
    Rectangle { id: dot; width: 5; height: 3; anchors.centerIn: parent }
    function show() {
        console.log(pane.x, pane.y, pane.width, pane.height, dot.x, dot.y)
    }
    Component.onCompleted: {
        show()
        width = 40
        height = 30
        show()
        pane.anchors.rightMargin = 3
        dot.anchors.horizontalCenterOffset = 4
        show()
        Qt.quit()
    }
}
