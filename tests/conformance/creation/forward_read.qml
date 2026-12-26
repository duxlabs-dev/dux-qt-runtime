import QtQuick

Item {
    property int result: { console.log("result"); return later * 2 }
    property int later: { console.log("later"); return 3 }
    onLaterChanged: console.log("changed", later)

    Component.onCompleted: {
        console.log(result)
        Qt.quit()
    }
}
