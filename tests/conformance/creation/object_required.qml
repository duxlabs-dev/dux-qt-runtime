import QtQuick

Item {
    Component {
        id: make
        QtObject {
            required property int n
            property int twice: n * 2
            onNChanged: console.log("changed", n)
            Component.onCompleted: console.log("completed", n, twice)
        }
    }

    Component.onCompleted: {
        let obj = make.createObject(this, {n: 3})
        console.log(obj.twice)
        Qt.quit()
    }
}
