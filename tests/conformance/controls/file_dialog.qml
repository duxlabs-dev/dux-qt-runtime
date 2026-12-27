import QtQuick
import QtQuick.Dialogs
Item {
    FileDialog {id:f;nameFilters:["Images (*.png *.jpg)","Text (*.txt)"]; onRejected:console.log("reject",visible,result);onAccepted:console.log("accept",visible,result)}
    FolderDialog {id:dir}
    Component.onCompleted:{
        console.log(f.flags,f.modality,f.popupType,f.result,f.visible,f.nameFilters.length,f.selectedNameFilter.index,f.selectedFiles.length)
        console.log(dir.flags,dir.modality,dir.popupType,dir.visible,dir.selectedFolder,dir.options)
        f.fileMode=FileDialog.SaveFile;f.selectedFile="file:///tmp/test-document";f.defaultSuffix=".txt"
        console.log(f.selectedFile,f.selectedFiles[0],f.defaultSuffix,f.result)
        f.accept();console.log(f.result);f.reject();console.log(f.result);f.done(7);console.log(f.result)
        console.log(FolderDialog.DontResolveSymlinks,FolderDialog.ReadOnly,FolderDialog.DontUseNativeDialog,FolderDialog.ShowDirsOnly)
        Qt.quit()
    }
}
