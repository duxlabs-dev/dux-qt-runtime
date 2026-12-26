import QtQuick

Item {
    property bool yes: false
    property int n: 1
    property bool test: { console.log("evaluate"); return yes && n > 0 }

    Component.onCompleted: {
        n++
        yes = true
        n++
        n = 0
        console.log(test)
        Qt.quit()
    }
}
