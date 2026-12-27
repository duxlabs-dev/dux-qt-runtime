import QtQuick

QtObject {
    Component.onCompleted: {
        try {
            let result = Qt.include("qt_include/foo.js")
            console.log(result.status, result.OK, typeof triple)
        } catch (e) { console.log(String(e)) }
        Qt.quit()
    }
}
