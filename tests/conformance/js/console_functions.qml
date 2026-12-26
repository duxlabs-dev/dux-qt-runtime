import QtQuick

Item {
    function test(a) { return a }

    Component.onCompleted: {
        console.log(test, () => 3, Math.max, /foo/gi, new Error("message"))
        Qt.quit()
    }
}
