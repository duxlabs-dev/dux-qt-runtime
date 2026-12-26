import QtQuick
import QtQuick.Controls.Basic
Window {
    id: win
    width: 200; height: 200; visible: true
    ListModel { id: rows }
    Tumbler {
        id: tumbler
        width: 100; height: 180
        visibleItemCount: 3
        model: rows
        delegate: Item {
            required property int index
            required property string name
            objectName: name + index
        }
    }
    function fill(names, current) {
        rows.clear()
        for (const name of names) rows.append({name})
        tumbler.currentIndex = current
    }
    function shown(item) {
        const all = []
        for (const child of item.children) {
            if (child.name !== undefined && child.visible) all.push(child)
            else all.push(...shown(child))
        }
        return all
    }
    function show(what) {
        const items = shown(tumbler)
        const stale = items.filter(c => c.index < 0 || rows.get(c.index).name !== c.name)
        const near = items.filter(c => Math.abs(c.index - tumbler.currentIndex) < 2)
        console.log(what, tumbler.count, tumbler.currentIndex, tumbler.currentItem?.objectName, stale.length,
            tumbler.wrap ? "" : near.map(c => c.objectName).sort().join())
    }
    property var steps: [
        ["filled", () => fill("abcde", 0)],
        ["remove the current first", () => rows.remove(0)],
        ["insert before the first", () => rows.insert(0, {name: "f"})],
        ["filled", () => fill("abcde", 2)],
        ["remove before the current", () => rows.remove(0)],
        ["insert before the current", () => rows.insert(0, {name: "g"})],
        ["insert after the current", () => rows.insert(3, {name: "h"})],
        ["remove the current", () => rows.remove(tumbler.currentIndex)],
        ["move the current", () => rows.move(tumbler.currentIndex, 0, 1)],
        ["move past the current", () => rows.move(2, 0, 1)],
        ["append", () => rows.append({name: "i"})],
        ["remove the last", () => rows.remove(rows.count - 1)],
        ["choose the last", () => tumbler.currentIndex = rows.count - 1],
        ["remove the current last", () => rows.remove(rows.count - 1)],
    ]
    property int step: 0
    property bool wrapped: false
    Timer {
        interval: 60; repeat: true; running: true
        onTriggered: {
            if (win.step > 0) win.show(win.steps[win.step - 1][0])
            if (win.step === win.steps.length) {
                if (win.wrapped) return Qt.quit()
                win.wrapped = true
                win.step = 0
                console.log("wrapped")
            }
            tumbler.wrap = win.wrapped
            win.steps[win.step++][1]()
        }
    }
}
