import QtQuick

Item {
    property int n: 1
    property int a: n * 2
    property int b: n + 1
    property int sum: a + b
    onSumChanged: console.log(a, b, sum)

    Component.onCompleted: {
        n = 3
        console.log("end", sum)
        Qt.quit()
    }
}
