import QtQuick
Item {
    id: root
    Repeater { id: r1; delegate: Item { required property var modelData; Component.onCompleted: console.log(modelData.name, modelData.children?.length, typeof modelData.children?.[0]?.parent, modelData.children?.[0]?.parent?.name) } }
    Component.onCompleted: {
        const t = { name: "top", children: [] }
        for (let i = 0; i < 40; i++) t.children.push({ name: "c" + i, parent: t })
        r1.model = [t]
        console.log("again")
        r1.model = [t]
        const s = { a: 1 }
        console.log("shared")
        r1.model = [{ name: "x", p: s, q: s }]
        r1.model = [{ name: "x", p: { a: 1 }, q: { a: 1 } }]
        Qt.quit()
    }
}
