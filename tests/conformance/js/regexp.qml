import QtQuick

Item {
    Component.onCompleted: {
        let pattern = /(ab)(\d+)/g
        console.log(pattern.exec("ab12 ab34"), pattern.lastIndex)
        console.log("ab12".replace(pattern, "$2:$1"))
        Qt.quit()
    }
}
