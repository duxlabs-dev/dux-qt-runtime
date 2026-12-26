import QtQuick

Item {
    property var source: null
    property int fallback: 4
    property int value: source ?? fallback
    onValueChanged: console.log(value)

    Component.onCompleted: {
        source = 0
        fallback = 9
        source = undefined
        Qt.quit()
    }
}
