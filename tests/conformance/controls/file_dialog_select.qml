import QtQuick
import QtQuick.Dialogs

// Only a dialog to save in selects a file that isn't there.
Item {
    FileDialog {
        id: d
        onSelectedFileChanged: console.log("selected", selectedFile)
        onCurrentFileChanged: console.log("current", currentFile)
        onSelectedFilesChanged: console.log("many", selectedFiles)
        onCurrentFilesChanged: console.log("currents", currentFiles)
    }
    Component.onCompleted: {
        for (const mode of [FileDialog.OpenFile, FileDialog.SaveFile]) {
            d.fileMode = mode;
            for (const p of ["selectedFile", "currentFile"]) {
                for (const u of ["file:///nowhere/new.txt", "file:///etc/passwd"]) {
                    console.log("--", mode, p, u);
                    d[p] = u;
                    console.log(d.selectedFile, d.currentFile, d.selectedFiles, d.currentFiles);
                }
            }
        }
        d.currentFiles = ["file:///etc/passwd", "file:///nowhere/b"];
        console.log(d.selectedFiles);
        Qt.quit();
    }
}
