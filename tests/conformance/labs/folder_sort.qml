import QtQml
import Qt.labs.folderlistmodel
FolderListModel {
    folder: Qt.resolvedUrl("entries")
    showDirs: false
    sortField: FolderListModel.Size
    property int step: 0
    onStatusChanged: if(status===FolderListModel.Ready) {
        let names = []
        for (let i=0;i<count;i++) names.push(get(i,"fileName"))
        console.log(step,names.join(","))
        if (++step===1) sortReversed = true
        else if (step===2) sortField = FolderListModel.Type
        else if (step===3) sortCaseSensitive = false
        else if (step===4) sortField = FolderListModel.Name
        else if (step===5) sortCaseSensitive = true
        else Qt.quit()
    }
}
