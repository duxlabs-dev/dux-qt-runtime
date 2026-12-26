import QtQuick
Item {
    property string token: "part"
    property alias result: leaf.captured
    Item {
        property string token: "middle"
        Item { id: leaf; property string captured: token }
    }
}
