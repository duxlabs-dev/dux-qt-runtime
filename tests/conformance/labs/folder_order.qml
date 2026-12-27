import QtQml
import Qt.labs.folderlistmodel
FolderListModel {
    folder: Qt.resolvedUrl("entries")
    nameFilters: ["*.txt"]
    Component.onCompleted: console.log("complete", status, count)
    onStatusChanged: {
        console.log("status", status, count)
        if(status===FolderListModel.Ready) Qt.quit()
    }
    onCountChanged: console.log("count",status,count)
    onFolderChanged: console.log("folder", status, count)
}
