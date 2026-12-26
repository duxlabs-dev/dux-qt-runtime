import QtQuick

Item {
    Component { id: make; QtObject { required property int n } }

    Component.onCompleted: {
        console.log(make.createObject(this))
        let obj = make.createObject(this, {n: 6})
        console.log(obj, obj && obj.n, make.status)
        Qt.quit()
    }
}
