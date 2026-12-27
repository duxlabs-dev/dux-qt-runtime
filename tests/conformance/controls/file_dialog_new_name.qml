import QtQuick
import QtQuick.Dialogs
import QtQuick.Dialogs as D

// The name to save under, given with the mode in either order.
Item {
    FileDialog { id: a; fileMode: FileDialog.SaveFile; selectedFile: "file:///nowhere/new.txt" }
    FileDialog { id: b; selectedFile: "file:///nowhere/new.txt"; fileMode: FileDialog.SaveFile }
    FileDialog { id: c; fileMode: D.FileDialog.SaveFile; selectedFile: "file:///nowhere/new.txt" }
    FileDialog { id: d; fileMode: FileDialog.SaveFile; selectedFile: "file:///nowhere/" + "new.txt" }
    FileDialog { id: e; selectedFile: "file:///nowhere/" + "new.txt"; fileMode: FileDialog.SaveFile }
    FileDialog { id: f; fileMode: FileDialog.SaveFile; currentFile: "file:///nowhere/new.txt" }
    Component.onCompleted: {
        for (const x of [a, b, c, d, e, f])
            console.log(x.fileMode, x.selectedFile, x.currentFile);
        Qt.quit();
    }
}
