import QtQuick

Item {
    Component {
        id: make
        Item {
            property alias number: child.n
            QtObject { id: child; required property int n }
        }
    }

    Component.onCompleted: {
        let obj = make.createObject(this, {number: 8})
        console.log(obj, obj && obj.number, JSON.stringify(make.errorString()))
        Qt.quit()
    }
}
