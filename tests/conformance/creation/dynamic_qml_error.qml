import QtQuick

Item {
    Component.onCompleted: {
        try { Qt.createQmlObject("import QtQuick; Item { wrongField: 3 }", this, "Broken.qml") }
        catch (e) { console.log(JSON.stringify(String(e))); console.log(e.qmlErrors[0].message) }
        Qt.quit()
    }
}
