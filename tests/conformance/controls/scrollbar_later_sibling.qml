import QtQuick
import QtQuick.Controls.Basic

// A scroll bar must not ask for the size of its Flickable before what that size names was created.
Item {
    id: root
    width: 300
    height: 200
    property real padding: 10

    Flickable {
        id: scroll
        width: parent.width - root.padding * 2
        height: Math.max(0, footer.y - y)
        contentWidth: width
        contentHeight: body.implicitHeight + 4
        ScrollBar.vertical: ScrollBar {
            id: bar
            policy: ScrollBar.AlwaysOn
        }

        Column {
            id: body
            width: scroll.width - 4
            Rectangle {
                width: parent.width
                height: 356
            }
        }
    }

    Flow {
        id: footer
        anchors.bottom: parent.bottom
        width: Math.min(children.reduce((all, item) => all + item.width, 0), parent.width)
        Rectangle {
            width: 40
            height: 20
        }
    }

    Component.onCompleted: {
        console.log(scroll.width, scroll.height, scroll.contentHeight, footer.width);
        console.log(bar.size, bar.position, bar.height, bar.x + bar.width);
        Qt.quit();
    }
}
