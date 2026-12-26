import QtQuick

Item {
    signal ping()

    Component.onCompleted: {
        let n = 0
        let fn = () => console.log(++n)
        ping.connect(fn)
        ping()
        ping.disconnect(fn)
        ping()
        console.log(n)
        Qt.quit()
    }
}
