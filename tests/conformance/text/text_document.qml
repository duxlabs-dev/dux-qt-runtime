import QtQuick

Item {
    id: root
    property bool done: false
    property int step: 0

    function show(n) {
        const d = e.textDocument;
        console.log(n, String(d.source).replace(/.*\//, ""), d.modified, d.status, d.errorString, JSON.stringify(e.text));
    }

    TextEdit {
        id: e
        text: "replaced by the file"
        textDocument.source: "text_document.txt"
    }
    Connections {
        id: c
        target: null
        function onStatusChanged() { console.log("status", e.textDocument.status); }
        function onSourceChanged() { console.log("source"); }
        function onModifiedChanged() { console.log("modified", e.textDocument.modified); }
        function onErrorStringChanged() { console.log("error"); }
    }
    Timer { id: soon; interval: 50; onTriggered: root.next() }

    function next() {
        const d = e.textDocument;
        switch (step++) {
        case 0:
            show("loaded");
            c.target = d;
            e.insert(0, "x");
            d.source = Qt.resolvedUrl("text_document_missing.txt");
            show("refused");
            d.modified = false;
            break;
        case 1:
            d.source = Qt.resolvedUrl("text_document_missing.txt");
            show("missing");
            break;
        case 2:
            d.source = Qt.resolvedUrl("text_document.txt");
            show("again");
            break;
        case 3:
            e.text = "set";
            show("set");
            e.insert(0, "a");
            e.undo();
            show("undone");
            e.redo();
            show("redone");
            break;
        case 4:
            d.saveAs("http://localhost/c");
            show("not local");
            d.saveAs("file:///no/such/directory/x.txt");
            show("not written");
            break;
        default:
            done = true;
            return;
        }
        soon.start();
    }
    Component.onCompleted: next()
}
