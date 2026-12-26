import QtQuick

Item {
    property int seed: 4
    Component {
        id: make
        QtObject {
            property int value: { console.log("eval"); return seed * 2 }
            Component.onCompleted: console.log("created", value)
        }
    }

    Component.onCompleted: {
        let obj = make.createObject(this, {value: 9})
        seed = 8
        console.log(obj.value)
        Qt.quit()
    }
}
