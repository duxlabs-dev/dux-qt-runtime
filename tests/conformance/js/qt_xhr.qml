import QtQuick

QtObject {
    Component.onCompleted: {
        let x = new XMLHttpRequest()
        console.log(x.readyState, x.UNSENT, x.OPENED, x.HEADERS_RECEIVED, x.LOADING, x.DONE)
        x.onreadystatechange = function() { console.log("state", x.readyState) }
        x.open("GET","file:///tmp/test")
        x.setRequestHeader("X-Test","foo")
        x.abort()
        console.log(x.readyState)
        Qt.quit()
    }
}
