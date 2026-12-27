import QtQml
import Qt.labs.folderlistmodel
FolderListModel {
    folder: Qt.resolvedUrl("entries")
    showHidden: true
    showDotAndDotDot: true
    onStatusChanged: if(status===FolderListModel.Ready) {
        console.log(showDot, showDotDot, showDotAndDotDot)
        for(let i=0;i<count;i++) console.log(get(i,"fileName"),get(i,"fileBaseName"), get(i,"fileSuffix"), isFolder(i))
        Qt.quit()
    }
}
