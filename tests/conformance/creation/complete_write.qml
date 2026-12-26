import QtQuick

Item {
    property int n: 1
    Item {
        property int value: n * 3
        onValueChanged: console.log("child changed", value)
        Component.onCompleted: console.log("child sees", value)
    }

    Component.onCompleted: {
        console.log("root")
        n = 2
        Qt.quit()
    }
}
