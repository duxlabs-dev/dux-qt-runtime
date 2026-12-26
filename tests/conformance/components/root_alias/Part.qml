import QtQuick
Item {
    property alias label: inner.objectName
    property alias content: inner
    Item { id: inner }
}
