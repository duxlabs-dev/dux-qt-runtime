import QtQuick

Item {
    property int count: 12
    signal ping()
    function run() {}

    Component.onCompleted: {
        console.log("count" in this, "run" in this, "ping" in this, "missing" in this)
        Qt.quit()
    }
}
