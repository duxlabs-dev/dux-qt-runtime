import QtQuick

Item {
    id: outer
    property int value: 8
    Item {
        id: inner
        property int value: 3
        property int total: outer.value + value
    }

    Component.onCompleted: {
        console.log(inner.total, outer.value, inner.value)
        Qt.quit()
    }
}
