import QtQuick
import "qt_script/main.js" as Script

QtObject {
    Component.onCompleted: {
        console.log(Script.answer())
        Qt.quit()
    }
}
