import QtQuick

Item {
    id: root
    property int a: 1
    property int b: 2
    property string key: "a"
    property int result: root[key]
    onResultChanged: console.log(result)

    Component.onCompleted: {
        key = "b"
        b = 7
        a = 6
        key = "a"
        Qt.quit()
    }
}
