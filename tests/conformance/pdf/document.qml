import QtQuick
import QtQuick.Pdf
PdfDocument {
    source: "fixtures/sample.pdf"
    onStatusChanged: console.log("status",status,pageCount,error)
    Component.onCompleted: {
        console.log("completed", status,pageCount)
        console.log(PdfDocument.Null,PdfDocument.Loading,PdfDocument.Ready,PdfDocument.Unloading,PdfDocument.Error)
        console.log(title,author,subject,creator,maxPageWidth,maxPageHeight)
        console.log(pagePointSize(0).height,pagePointSize(1).width,pageLabel(0))
        console.log(pageIndexForLabel("2"),pageIndexForLabel("A"))
        Qt.quit()
    }
}
