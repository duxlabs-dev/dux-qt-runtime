import QtQuick

Item {
    property int n: 1
    readonly property int value: n + 1

    Component.onCompleted: {
        try { value = 2 } catch (e) { console.log(String(e)) }
        n++
        console.log(value)
        Qt.quit()
    }
}
