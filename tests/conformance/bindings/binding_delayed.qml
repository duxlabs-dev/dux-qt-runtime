import QtQuick

Item {
    id: root
    property int n: 2
    property int result
    Binding { target: root; property: "result"; value: root.n * 2; delayed: true }

    Component.onCompleted: {
        console.log("start", result)
        n = 7
        n = 9
        console.log("now", result)
        Qt.callLater(() => { console.log("later", result); Qt.quit() })
    }
}
