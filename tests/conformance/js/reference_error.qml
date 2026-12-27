import QtQuick

Item {
    Component.onCompleted: {
        try { console.log(noSuchName) } catch (e) { console.log(String(e), e.name, e.lineNumber) }
        Qt.quit()
    }
}
