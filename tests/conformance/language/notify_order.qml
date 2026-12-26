import QtQuick

Item {
    property int n: 1
    onNChanged: console.log("declared", n)

    Component.onCompleted: {
        nChanged.connect(() => console.log("connected", n))
        n = 2
        n = 2
        n = 3
        Qt.quit()
    }
}
