import QtQuick
Item {
    id: root
    Component { id: c; Item { required property int n; Component.onCompleted: console.log("made"); Component.onDestruction: console.log("unmade") } }
    Component { id: d; Item { property int n; property int m: undefined + 1; property string s: nope; Component.onCompleted: console.log("made d"); Component.onDestruction: console.log("unmade d") } }
    Component.onCompleted: {
        console.log("sync"); let i = c.incubateObject(root, {}, Qt.Synchronous); console.log(i.status, String(i.object).split("_")[0]);
        console.log("async"); i = c.incubateObject(root, {}); console.log(i.status, i.object); i.onStatusChanged = s => console.log("status", s, i.object);
        i.forceCompletion(); console.log("forced", i.status, i.object);
        console.log("values"); i = d.incubateObject(root, { n: "x", zz: 4 }, Qt.Synchronous); console.log(i.status, String(i.object).split("_")[0]);
        i = c.incubateObject(root); i.onStatusChanged = s => { console.log("late", s); Qt.quit() }
    }
}
