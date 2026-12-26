import QtQuick
import QtQuick.Pdf
Item {
    PdfDocument { id: d; onStatusChanged: function(status) { console.log("status", status, pageCount, error) } }
    PdfSelection { id: s; document: d; page: 0 }
    Component.onCompleted: {
        d.source = "fixtures/sample.pdf"
        console.log(s.renderScale,s.hold,s.text.length)
        s.selectAll()
        console.log("selected",s.text)
        s.clear()
        console.log("empty",s.text.length)
        d.source = "fixtures/protected.pdf"
        d.password = "test"
        console.log("reopened",d.status,d.pageCount,d.title)
        Qt.quit()
    }
}
