import QtQuick
import QtQuick.Pdf
Item {
    PdfDocument { id: d; source: "fixtures/sample.pdf" }
    PdfSearchModel { id: s; document: d; searchString: "PDF" }
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (s.status !== PdfSearchModel.Finished) return
            console.log(s.count,s.rowCount(),s.currentPage,s.currentResult,s.status)
            s.currentResult=1
            console.log(s.currentResult,s.currentPage)
            for(let role of [0,256,257,258,259,260,261]) {
                let v=s.data(s.index(0,0),role)
                if(v!==undefined&&role!==258)console.log(role,"["+v+"]")
            }
            Qt.quit()
        }
    }
}
