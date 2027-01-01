import QtQuick

// An item tells of visibleChildren once when it is hidden or shown with its children: after them and itself.
Item {
    id: root

    property bool logs: false
    function names(item) { return Array.from(item.visibleChildren, c => c.objectName).join("") }
    function run(what, change) { logs = true; console.log("--", what); change(); logs = false }

    component Told: Item {
        onVisibleChanged: if (root.logs) console.log(objectName, visible, parent ? root.names(parent) : "")
        onVisibleChildrenChanged: if (root.logs) console.log(objectName, "has", root.names(this))
    }

    Told {
        id: page
        objectName: "page"

        Told {
            id: list
            objectName: "list"
            Told { id: a; objectName: "a" }
            Told { id: b; objectName: "b"; visible: false }
            Told { id: c; objectName: "c" }
        }
        Told { id: foot; objectName: "foot" }
    }
    Told { id: other; objectName: "other" }
    Item { id: outer; Item { id: inner; Item { id: leaf } } }

    property string shown: names(list)
    onShownChanged: if (logs) console.log("shown", shown)

    Component.onCompleted: {
        run("hide", () => page.visible = false)
        run("hide a, show b", () => { a.visible = false; b.visible = true })
        run("show", () => page.visible = true)
        run("hide list", () => list.visible = false)
        run("hide around it", () => page.visible = false)
        run("show in hidden", () => list.visible = true)
        run("show again", () => page.visible = true)
        run("back at once", () => {
            const show = () => { b.visibleChanged.disconnect(show); b.visible = false; foot.visible = false }
            b.visibleChanged.connect(show)
            page.visible = false
        })
        run("written by a child", () => {
            const report = () => console.log("inner has", inner.visibleChildren.length)
            const write = () => {
                leaf.visibleChanged.disconnect(write)
                outer.visible = true
                inner.visible = false
                inner.visibleChildrenChanged.connect(report)
            }
            leaf.visibleChanged.connect(write)
            inner.visibleChanged.connect(() => console.log("inner", inner.visible))
            outer.visible = false
            console.log(outer.visible, inner.visible, leaf.visible)
        })
        Qt.quit()
    }
}
