import QtQuick

QtObject {
    Component.onCompleted: {
        console.log(JSON.stringify([Qt.platform.os, Qt.platform.pluginName, Qt.uiLanguage]))
        console.log(Qt.application.state, Qt.application.active, Qt.application.layoutDirection)
        console.log(Qt.styleHints.startDragDistance, Qt.styleHints.mouseDoubleClickInterval, Qt.styleHints.cursorFlashTime, Qt.styleHints.startDragTime, Qt.styleHints.mousePressAndHoldInterval)
        Qt.application.name = "Demo"
        Qt.application.displayName = "Example"
        console.log(Qt.application.name, Qt.application.displayName)
        Qt.quit()
    }
}
