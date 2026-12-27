import QtQuick
import Quickshell

// A document asked for once more with a query is still the same file to whoever reads a message.
ShellRoot {
    id: root
    function make(url) {
        Qt.createComponent(url, Component.PreferSynchronous, root).createObject(root);
    }
    Component.onCompleted: {
        make("revisions/Warns.qml");
        make("revisions/Warns.qml?revision=1");
    }
    Timer { running: true; interval: 100; onTriggered: Qt.quit() }
}
