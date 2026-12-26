import QtQuick

Item {
    Component.onCompleted: {
        console.log(undefined, null, true, false, -0, 1.125, 1e30, NaN, Infinity, -Infinity)
        console.log("two words", "a,b", "x\ty")
        Qt.quit()
    }
}
