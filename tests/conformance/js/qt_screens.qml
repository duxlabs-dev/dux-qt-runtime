import QtQuick

QtObject {
    Component.onCompleted: {
        console.log(Qt.application.supportsMultipleWindows, Qt.application.screens.length)
        let s = Qt.application.screens[0]
        if (s) for (let k of ["name", "model", "manufacturer", "serialNumber", "width", "height", "desktopAvailableWidth", "desktopAvailableHeight", "virtualX", "virtualY", "devicePixelRatio", "orientation", "primaryOrientation", "logicalPixelDensity", "pixelDensity"])
            console.log(k, s[k])
        Qt.quit()
    }
}
