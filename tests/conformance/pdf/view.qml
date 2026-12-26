import QtQuick
import QtQuick.Pdf
PdfMultiPageView {
    width: 400; height: 600
    document: PdfDocument { source:"fixtures/sample.pdf" }
    Component.onCompleted: {
        console.log(currentPage,renderScale,pageRotation,backEnabled,forwardEnabled)
        scaleToWidth(400,600)
        console.log(renderScale)
        scaleToPage(400,600)
        console.log(renderScale)
        Qt.quit()
    }
}
