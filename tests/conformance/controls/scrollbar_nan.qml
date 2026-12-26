import QtQuick
import QtQuick.Templates as T

T.ScrollBar {
    size: 0.3
    minimumSize: 0.1
    Component.onCompleted: {
        minimumSize = NaN
        console.log(size, minimumSize, visualSize, visualPosition)
        size = NaN
        console.log(size, minimumSize, visualSize, visualPosition)
        position = 0.2
        position = NaN
        console.log(position, visualPosition)
        size = Infinity
        minimumSize = Infinity
        console.log(size, minimumSize, visualSize, visualPosition)
        stepSize = 0.1
        stepSize = NaN
        console.log(stepSize)
        Qt.quit()
    }
}
