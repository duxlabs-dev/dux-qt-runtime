import QtQuick
import Qt.labs.platform as P

Item {
    id: root
    property bool done: false

    P.FileDialog {
        id: one
        onFileChanged: console.log("file", file)
        onFilesChanged: console.log("files", files)
        onFileModeChanged: console.log("mode", fileMode)
        onOptionsChanged: console.log("options", options)
        onNameFiltersChanged: console.log("filters", nameFilters)
        onDefaultSuffixChanged: console.log("suffix", defaultSuffix)
        onAcceptLabelChanged: console.log("accept", acceptLabel)
        onRejectLabelChanged: console.log("reject", rejectLabel)
        onTitleChanged: console.log("title", title)
        onFlagsChanged: console.log("flags")
        onModalityChanged: console.log("modality", modality)
        onResultChanged: console.log("result", result)
        onAccepted: console.log("accepted", result)
        onRejected: console.log("rejected", result)
    }
    P.FileDialog {
        id: written
        file: "file:///tmp/a.txt"
        nameFilters: ["Text (*.txt *.md)", "*.png"]
        selectedNameFilter.index: 0
        Item {}
    }
    P.FileDialog { id: unselected; nameFilters: ["Text (*.txt)"] }
    P.FolderDialog {
        id: where
        onFolderChanged: console.log("folder", folder)
        onResultChanged: console.log("folder result", result)
        onAccepted: console.log("folder accepted")
        onRejected: console.log("folder rejected")
    }

    Component.onCompleted: {
        console.log("-- made");
        console.log(one.visible, one.flags, one.modality, one.result, one.title === "", one.parentWindow === null);
        console.log(one.nameFilters, one.selectedNameFilter.index, one.selectedNameFilter.extensions, one.file == "");
        console.log(written.files, written.currentFile == "", written.data.length);
        console.log(written.selectedNameFilter.index, written.selectedNameFilter.name, written.selectedNameFilter.extensions);
        console.log(unselected.selectedNameFilter.index, unselected.selectedNameFilter.name === "");
        console.log("-- files");
        one.file = "file:///tmp/b.txt";
        one.file = "file:///tmp/b.txt";
        one.currentFile = "file:///tmp/c.txt";
        console.log(one.currentFile, one.currentFiles, one.file);
        one.currentFiles = ["file:///tmp/d", "file:///tmp/e"];
        console.log(one.currentFile, one.currentFiles.length);
        one.folder = "file:///tmp";
        console.log("-- filters");
        const f = one.selectedNameFilter;
        f.indexChanged.connect(i => console.log("index", i));
        f.nameChanged.connect(n => console.log("name", n));
        f.extensionsChanged.connect(e => console.log("extensions", e));
        one.nameFilters = ["Text (*.txt *.md)", "Pictures (*.png)"];
        one.nameFilters = ["Text (*.txt *.md)", "Pictures (*.png)"];
        one.nameFilters = [];
        one.nameFilters = ["Sound (*.ogg)"];
        one.nameFilters = undefined;
        console.log("-- options");
        one.fileMode = P.FileDialog.SaveFile;
        one.options = P.FileDialog.ReadOnly | P.FileDialog.DontConfirmOverwrite;
        one.options = undefined;
        one.defaultSuffix = ".txt";
        one.defaultSuffix = "md";
        one.defaultSuffix = undefined;
        one.acceptLabel = "yes";
        one.acceptLabel = undefined;
        one.rejectLabel = "no";
        one.rejectLabel = undefined;
        one.title = "t";
        one.flags = Qt.Tool;
        one.modality = Qt.NonModal;
        console.log("-- results");
        one.accept();
        one.accept();
        one.reject();
        one.done(7);
        one.close();
        console.log("-- folder");
        where.currentFolder = "file:///tmp/x";
        console.log(where.folder == "", where.currentFolder);
        where.folder = "file:///usr";
        console.log(where.currentFolder);
        where.reject();
        where.accept();
        console.log(P.FileDialog.OpenFile, P.FileDialog.OpenFiles, P.FileDialog.SaveFile, P.FileDialog.ShowDirsOnly,
                    P.FileDialog.DontResolveSymlinks, P.FileDialog.DontUseNativeDialog, P.FileDialog.HideNameFilterDetails,
                    P.FileDialog.DontUseCustomDirectoryIcons, P.FileDialog.Accepted, P.FileDialog.Rejected);
        console.log(P.FolderDialog.ShowDirsOnly, P.FolderDialog.DontConfirmOverwrite, P.FolderDialog.HideNameFilterDetails);
        done = true;
    }
}
