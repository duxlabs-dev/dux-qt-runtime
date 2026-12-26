import QtQuick

Item {
    Component.onCompleted: {
        console.log(Qt.MouseEventNotSynthesized, Qt.MouseEventSynthesizedBySystem,
                    Qt.MouseEventSynthesizedByQt, Qt.MouseEventSynthesizedByApplication)
        Qt.quit()
    }
}
