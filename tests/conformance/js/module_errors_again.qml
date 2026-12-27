// A module that can't be linked fails for each document that imports it, not only for the first.
import QtQuick
Item {
    Component.onCompleted: {
        for (const name of ["Broken", "BrokenToo"]) {
            const made = Qt.createComponent(`module_errors_again/${name}.qml`).createObject(this);
            console.log(name, made.kind);
        }
        Qt.quit();
    }
}
