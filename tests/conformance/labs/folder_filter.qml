import QtQml
import Qt.labs.folderlistmodel
FolderListModel {
    folder: Qt.resolvedUrl("entries")
    rootFolder: folder
    showDirsFirst: true
    nameFilters: ["*.txt"]
    caseSensitive: false
    sortReversed: true
    onStatusChanged: if(status===FolderListModel.Ready) {
        console.log(count, parentFolder, indexOf(Qt.resolvedUrl("entries/b.dat")))
        for(let i=0;i<count;i++) console.log(get(i,"fileName"), get(i,"fileBaseName"), get(i,"fileSuffix"))
        Qt.quit()
    }
}
