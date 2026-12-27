import QtQuick

QtObject {
    Component.onCompleted: {
        console.log("%2-%1 %1 %10".arg("one").arg(2), "%1".arg(1.23456789), "%1".arg(true))
        console.log(Qt.md5("abc"), Qt.btoa("hello"), Qt.atob("aGVsbG8="), Qt.btoa("é"))
        console.log("a".localeCompare("c"), "a".localeCompare("A"), "a".localeCompare("a"))
        console.log(String(Qt.url("foo bar")), Qt.platform.os)
        Qt.quit()
    }
}
