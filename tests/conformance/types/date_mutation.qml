import QtQuick

Item {
    property date stamp: new Date(0)
    onStampChanged: console.log("changed", stamp.getTime())

    Component.onCompleted: {
        let d = stamp
        d.setUTCFullYear(2000)
        console.log(d.toISOString(), stamp.toISOString())
        stamp.setUTCMonth(4)
        console.log(stamp.toISOString())
        Qt.quit()
    }
}
