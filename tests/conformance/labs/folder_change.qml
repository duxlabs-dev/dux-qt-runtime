import QtQml
import Qt.labs.folderlistmodel
FolderListModel {
    folder: Qt.resolvedUrl("entries")
    property int step: 0
    onFolderChanged: console.log("folder", status, count)
    onStatusChanged: {
        console.log("status", status, count)
        if(status===FolderListModel.Ready) {
            if (++step===1) Qt.callLater(function() { folder = Qt.resolvedUrl("entries/Sub") })
            else Qt.callLater(Qt.quit)
        }
    }
}
