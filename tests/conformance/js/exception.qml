import QtQuick

Item {
    function fail() { throw new TypeError("bad value") }

    Component.onCompleted: {
        try { fail() } catch (e) { console.log(e.name, e.message, String(e), e.lineNumber) }
        finally { console.log("finally") }
        Qt.quit()
    }
}
