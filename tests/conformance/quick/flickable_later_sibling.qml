import QtQuick

// The size of a Flickable depends on what is declared after it.
Item {
    id: root
    width: 300
    height: 200
    property real padding: 10

    Flickable {
        id: scroll
        x: root.padding
        width: parent.width - root.padding * 2
        height: Math.max(0, footer.y - y - (footer.height > 0 ? 5 : 0))
        contentWidth: width
        contentHeight: body.implicitHeight + 4

        Column {
            id: body
            width: scroll.width - 4
            Rectangle {
                width: parent.width
                height: 300
            }
        }
    }

    Flow {
        id: footer
        anchors.bottom: parent.bottom
        width: parent.width
        Rectangle {
            width: 40
            height: 20
        }
    }

    Component.onCompleted: {
        console.log(scroll.width, scroll.height, scroll.contentWidth, scroll.contentHeight, body.width, footer.y);
        Qt.quit();
    }
}
