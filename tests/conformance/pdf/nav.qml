import QtQuick
import QtQuick.Pdf
PdfPageNavigator {
    function show() {console.log(currentPage,currentLocation.x,currentLocation.y,currentZoom,backAvailable,forwardAvailable)}
    Component.onCompleted: {
        show()
        jump(3, Qt.point(2,7),2)
        show()
        jump(4, Qt.point(5,6),0)
        show()
        back()
        show()
        forward()
        show()
        clear()
        show()
        Qt.quit()
    }
}
