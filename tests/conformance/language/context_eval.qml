import QtQuick

Item {
    id: root
    property int n: 9

    Component.onCompleted: {
        let n = 2
        console.log(eval("n + root.n"), n, root.n)
        Qt.quit()
    }
}
