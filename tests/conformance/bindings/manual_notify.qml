import QtQuick

Item {
    property int n: 2
    property int value: { console.log("evaluate"); return n }
    onNChanged: console.log("changed")

    Component.onCompleted: {
        nChanged()
        console.log(value)
        Qt.quit()
    }
}
