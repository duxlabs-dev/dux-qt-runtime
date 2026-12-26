import QtQuick

Item {
    id: root
    property int n: 4
    Binding { root.width: root.n; root.height: root.n * 2 }

    Component.onCompleted: {
        console.log(width,height)
        n++
        console.log(width,height)
        Qt.quit()
    }
}
