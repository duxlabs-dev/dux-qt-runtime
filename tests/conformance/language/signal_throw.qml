import QtQuick

Item {
    signal ping()
    onPing: { throw new Error("handler failed") }

    Component.onCompleted: {
        ping.connect(() => console.log("second"))
        try { ping() } catch (e) { console.log("caught", e) }
        console.log("returned")
        Qt.quit()
    }
}
