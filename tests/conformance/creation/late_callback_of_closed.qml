import QtQuick

Item {
    id: outer
    property var late: []
    property Component page: Component {
        Item {
            id: page
            property var found: []
            function ask() {
                outer.late.push(result => { console.log("told", result); page.found = result; console.log("not reached"); });
                outer.late.push(result => console.log("read", typeof page, page === null));
                outer.late.push(result => { console.log("read late"); if (found) console.log("not reached"); });
            }
            Component.onDestruction: console.log("gone")
        }
    }
    Loader { id: loader; sourceComponent: outer.page }
    Component.onCompleted: { loader.item.ask(); loader.active = false; closed.start() }
    Timer {
        id: closed
        interval: 50
        onTriggered: {
            for (const tell of outer.late) {
                try { tell([1]); } catch (e) { console.log(String(e)); }
            }
        }
    }
    Timer { interval: 200; running: true; onTriggered: Qt.quit() }
}
