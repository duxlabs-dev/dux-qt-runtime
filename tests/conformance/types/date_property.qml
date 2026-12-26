import QtQuick

QtObject {
    id: root
    property date stamp: new Date(0)
    Component.onCompleted: {
        let a = stamp
        a.setUTCHours(1)
        console.log(a.getTime(), stamp.getTime())
        stamp.setUTCSeconds(42)
        console.log(stamp.getTime())
        root.stamp.setUTCHours(2)
        console.log(stamp.getTime())
        let b = root.stamp
        b.setUTCMinutes(30)
        console.log(b.getTime(), root.stamp.getTime())
        Qt.quit()
    }
}
