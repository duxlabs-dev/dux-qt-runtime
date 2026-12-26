import QtQuick
import QtQuick.Pdf
Item {
 PdfDocument {id:d; source:"fixtures/sample.pdf"}
 PdfPageImage {id:p; document:d}
 PdfSearchModel {id:s; document:d}
 PdfLinkModel {id:l;document:d}
 Component.onCompleted:{
  let link=l.data(l.index(0,0),256)
  console.log(link.valid,link.page,link.rectangles.length,link.url.toString())
  console.log(s.count,s.currentResult,s.currentPage,s.status,s.currentResultLink.valid)
  console.log(d.pagePointSize(8).width, d.pageLabel(42),d.pagePointSize(-1).height)
 }
 Timer{interval:10;running:true;repeat:true;onTriggered:{if(p.status!==Image.Ready)return;console.log(p.sourceSize.width,p.sourceSize.height,String(p.source).endsWith("sample.pdf"),p.implicitWidth,p.status);Qt.quit()}}
}
