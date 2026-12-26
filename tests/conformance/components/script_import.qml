import QtQuick
import "script_import/Outer.js" as Outer

Item {
    Component.onCompleted: { console.log(Outer.calculate(6)); Qt.quit() }
}
