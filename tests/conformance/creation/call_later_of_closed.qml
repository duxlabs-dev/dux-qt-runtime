import QtQuick

Item {
    id: outer

    Component {
        id: part
        Item {
            id: inside
            property string name
            property var other: null
            function ask(how) {
                Qt.callLater(() => {
                    console.log(how, "runs");
                    if (other)
                        console.log("not reached");
                    console.log(how, "read", other);
                });
                Qt.callLater(plain, how);
            }
            function plain(how) { console.log(how, "function", other); }
        }
    }
    Loader { id: loader; sourceComponent: part }
    Loader { id: kept; sourceComponent: part }
    Component.onCompleted: {
        kept.item.ask("kept");
        loader.item.ask("unloaded");
        loader.active = false;
        const made = part.createObject(outer);
        made.ask("destroyed");
        made.destroy();
        const late = part.createObject(outer);
        late.destroy();
        late.ask("destroyed before");
    }
    Timer { interval: 100; running: true; onTriggered: Qt.quit() }
}
