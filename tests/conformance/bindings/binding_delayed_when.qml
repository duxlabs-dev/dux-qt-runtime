import QtQuick
Item {
    id: root
    property int n: 0
    property bool on: true
    Item { id: i; property int p: 1; onPChanged: { console.log("p", p) } }
    Binding { id: b; delayed: true; when: root.on; target: i; property: "p"; value: { console.log("eval", root.n); return root.n } }
    Binding { when: root.on; i.width: { console.log("w", root.n); return root.n } }
    Binding { target: i; property: "height"; when: root.on; value: 4 }
    Binding { target: i; property: "height"; when: root.n > 0; value: 8 }
    Component.onCompleted: {
        console.log("done", i.p, i.width, i.height)
        n = 3; n = 4
        console.log("now", i.p, i.width, i.height)
        Qt.callLater(() => {
            console.log("later", i.p, i.width)
            on = false
            console.log("off", i.p, i.width, i.height)
            Qt.callLater(() => { console.log("off later", i.p, i.width, i.height); n = 9; on = true;  console.log("on", i.p, i.width); 
               n = 0; console.log("h", i.height);
               Qt.callLater(() => { console.log("on later", i.p); Qt.quit() }) })
        })
    }
}
