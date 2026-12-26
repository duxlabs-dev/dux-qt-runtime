import QtQuick
import QtQuick.Pdf
Item {
    PdfDocument {
        id: d
        onPasswordRequired: console.log("password",status,pageCount,error)
        onStatusChanged: function(s) {console.log("status",status,pageCount,error)}
    }
    Component.onCompleted: {
        console.log("initial",d.status,d.error,d.maxPageWidth,d.maxPageHeight)
        d.source="fixtures/protected.pdf"
        console.log("locked",d.status,d.pageCount,d.error)
        d.password="test"
        console.log("opened",d.status,d.pageCount,d.error)
        Qt.quit()
    }
}
