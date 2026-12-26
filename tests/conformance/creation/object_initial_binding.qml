import QtQuick

Item {
    property int seed: 2
    Component { id: make; Item { property int n; Component.onCompleted: console.log("created", n) } }

    Component.onCompleted: {
        let obj = make.createObject(this, {n: Qt.binding(() => seed * 2)})
        seed = 5
        console.log(obj.n)
        Qt.quit()
    }
}
