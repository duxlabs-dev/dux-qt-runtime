import QtQuick
import "script_module/Numbers.js" as Numbers

Item {
    Component.onCompleted: { console.log(Numbers.values()); Qt.quit() }
}
