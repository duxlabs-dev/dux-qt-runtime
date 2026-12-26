import QtQuick

Item {
    Component.onCompleted: {
        console.debug("debug", 1)
        console.info("info", true)
        console.warn("warn", null)
        console.error("error", undefined)
        console.log("done")
        Qt.quit()
    }
}
