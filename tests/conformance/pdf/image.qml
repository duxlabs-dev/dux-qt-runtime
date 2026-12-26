import QtQuick
import QtQuick.Pdf
PdfPageImage {
    id: page
    document: PdfDocument {source:"fixtures/sample.pdf"}
    currentFrame:1
    sourceSize.width: 200
    Component.onCompleted: console.log("completed",status,frameCount,asynchronous,currentFrame)
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (page.status !== Image.Ready) return
            console.log(status,frameCount,sourceSize.width,sourceSize.height,implicitWidth,implicitHeight,currentFrame)
            Qt.quit()
        }
    }
}
