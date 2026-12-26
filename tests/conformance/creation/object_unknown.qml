import QtQuick

Item {
    Component { id: make; QtObject { property int n: 1 } }

    Component.onCompleted: {
        let obj = make.createObject(this, {bad: 7, n: 8})
        console.log(obj, obj.n, obj.bad)
        Qt.quit()
    }
}
