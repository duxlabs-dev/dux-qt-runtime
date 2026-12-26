import QtQuick
Item {
    id: root
    property int base: 1
    Item { id: i; property real zz: root.base * 10; onZzChanged: console.log("zz", zz) }
    Item { id: j; property real zz: root.base * 100 }
    Component { id: c; Binding { target: i; property: "zz"; value: 5 } }
    Component { id: d; Binding { target: i; property: "zz"; value: 6; restoreMode: Binding.RestoreNone } }
    Binding { id: b; property: "zz"; value: 77 }
    Component.onCompleted: {
        let x = c.createObject(root)
        console.log("made", i.zz)
        x.destroy()
        Qt.callLater(() => {
            console.log("gone", i.zz)
            root.base = 2
            console.log("base", i.zz)
            b.target = i
            console.log("target i", i.zz, j.zz)
            b.target = j
            console.log("target j", i.zz, j.zz)
            root.base = 3
            console.log("base 3", i.zz, j.zz)
            b.value = 78
            console.log("value", i.zz, j.zz)
            j.zz = 4
            console.log("assigned", j.zz)
            b.value = 79
            console.log("value", j.zz)
            b.property = "width"
            console.log("prop", j.zz, j.width)
            b.when = false
            console.log("when", j.zz, j.width)
            b.restoreMode = Binding.RestoreNone
            b.when = true
            b.when = false
            console.log("none", j.width)
            b.value = undefined
            b.when = true
            console.log("undef", j.width)
            Qt.quit()
        })
    }
}
