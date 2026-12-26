import QtQuick
import QtQuick.Pdf
Item {
    PdfDocument { id: doc; source: "fixtures/sample.pdf" }
    PdfLinkModel { id: links; document: doc; page: 0 }
    PdfBookmarkModel { id: marks; document: doc }
    Component.onCompleted: {
        for(let m of [doc.pageModel,links,marks]){
            console.log("size",m.rowCount(),m.columnCount())
            let idx=m.index(0,0)
            for(let role of [0,256,257,258,259,260,261,262,263]) {
                let v=m.data(idx,role)
                if (v!==undefined) console.log(role,typeof v,v.width !== undefined ? [v.width,v.height].join(",") : v.x !== undefined ? [v.x,v.y].join(",") : String(v))
            }
        }
        Qt.quit()
    }
}
