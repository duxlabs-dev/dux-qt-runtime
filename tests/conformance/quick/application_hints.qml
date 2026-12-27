import QtQuick

Item {
    Component.onCompleted: {
        console.log(Application === Qt.application, Application.styleHints === Qt.styleHints)
        console.log(Application.styleHints.startDragDistance, Application.styleHints.startDragTime)
        console.log(Application.name === Qt.application.name, Application.font === Qt.application.font)
        console.log(Qt.application.styleHints === Qt.styleHints)
        const name = Qt.application.name
        Application.name = "Agenda"
        console.log(Qt.application.name, Application.name)
        Qt.application.name = name
        console.log(Application.name === name)
        Qt.quit()
    }
}
