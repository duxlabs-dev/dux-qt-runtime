import QtQuick

Item {
    property url path: "images/a.png"

    Component.onCompleted: {
        console.log(path, String(path), Qt.resolvedUrl(path), path == "images/a.png")
        Qt.quit()
    }
}
