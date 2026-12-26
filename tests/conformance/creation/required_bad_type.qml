import QtQuick

Item {
    Component { id: make; QtObject { required property int n } }

    Component.onCompleted: {
        try { let obj = make.createObject(this, {n:"oops"}); console.log(obj, obj && obj.n) }
        catch (e) { console.log(String(e)) }
        console.log(JSON.stringify(make.errorString()))
        Qt.quit()
    }
}
