import QtQuick

Item {
    property int n: 0
    property bool ok: false
    property string text: ""
    onNChanged: console.log("n")
    onOkChanged: console.log("ok")
    onTextChanged: console.log("text")

    Component.onCompleted: {
        console.log("complete")
        Qt.quit()
    }
}
