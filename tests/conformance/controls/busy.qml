import QtQuick
import QtQuick.Controls
Item {
    BusyIndicator { id: indicator }
    Component.onCompleted: {
        console.log(indicator.running)
        indicator.running = false
        console.log(indicator.running)
        Qt.quit()
    }
}
