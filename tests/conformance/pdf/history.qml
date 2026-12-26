import QtQuick
import QtQuick.Pdf
PdfMultiPageView {
    width: 400; height: 600
    document: PdfDocument { source:"fixtures/sample.pdf" }
    Component.onCompleted: {
        console.log(currentPage,renderScale,pageRotation,backEnabled,forwardEnabled,currentPageRenderingStatus,searchString,selectedText,searchModel.count)
        goToPage(1)
        console.log(currentPage,renderScale,backEnabled,forwardEnabled)
        back()
        console.log(currentPage,renderScale,backEnabled,forwardEnabled)
        Qt.quit()
    }
}
