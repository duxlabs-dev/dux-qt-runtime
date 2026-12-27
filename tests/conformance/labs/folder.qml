import QtQml
import Qt.labs.folderlistmodel
FolderListModel {
    folder: Qt.resolvedUrl("entries")
    onStatusChanged: if(status===FolderListModel.Ready) {
        console.log(status, count, sortField, sortCaseSensitive, caseSensitive, showDirs, showFiles, showDirsFirst, showHidden, showOnlyReadable, showDotAndDotDot, showDot, showDotDot)
        console.log(FolderListModel.Null, FolderListModel.Loading, FolderListModel.Ready, FolderListModel.Name, FolderListModel.Time, FolderListModel.Size, FolderListModel.Type)
        for(let i=0;i<count;i++) {
            console.log(i,get(i,"fileName"), get(i,"fileBaseName"),get(i,"fileSuffix"),isFolder(i),get(i,"fileIsDir"),indexOf(get(i,"fileUrl")))
        }
        let j = indexOf(Qt.resolvedUrl("entries/z.txt"))
        console.log(get(j,"fileSize"),get(j,"filePath"), get(j,"fileURL"),get(j,"fileUrl"),get(j,"fileModified") instanceof Date,get(j,"fileAccessed") instanceof Date)
        let ix = index(j,0)
        console.log(get(-1,"fileName"), isFolder(-1), ix.row, ix.column, data(ix), data(ix,257), data(ix,261), data(ix,264), data(ix,265))
        console.log(parentFolder,rootFolder)
        Qt.quit()
    }
}
