import QtQuick

Item {
    property int first: { console.log("eval first"); return 4 }
    property int second: { console.log("eval second"); return first + 1 }
    onFirstChanged: console.log("first changed", first)
    onSecondChanged: console.log("second changed", second)

    Component.onCompleted: {
        console.log("complete", first, second)
        Qt.quit()
    }
}
