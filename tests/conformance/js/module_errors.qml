// A module that fails keeps what it exported before. One that can't be linked is undefined, and nothing of it ran.
import QtQuick
import "modules/throws.mjs" as Throws
import "modules/noexport.mjs" as Broken
Item {
    Component.onCompleted: {
        const a = Throws.a, b = typeof Broken;
        console.log(a, b);
        Qt.quit();
    }
}
