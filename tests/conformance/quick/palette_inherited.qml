import QtQuick
Window {
    id: w; visible: true; width: 100; height: 100
    palette.text: "red"
    palette.disabled.text: "#111111"
    onPaletteChanged: console.log("w changed", palette.text)
    Item {
        id: i
        palette.button: "green"
        onPaletteChanged: console.log("i changed", palette.text, palette.button)
        Item { id: n; onPaletteChanged: console.log("n changed", palette.text, palette.button) }
        Item { Item { id: c; onPaletteChanged: console.log("c changed", palette.text, palette.button) } }
        Text { id: t; text: "x"; color: palette.windowText; enabled: false }
    }
    Component { id: comp; Item {} }
    function all(s) {
        console.log(s, w.palette.text, i.palette.text, n.palette.text, c.palette.text, "|",
                    w.palette.button, i.palette.button, n.palette.button, c.palette.button, "|",
                    n.palette.disabled.text, n.palette.inactive.text, n.palette.active.text)
    }
    Component.onCompleted: {
        console.log(n.palette === n.palette, i.palette === n.palette, w.color, t.color)
        t.enabled = true
        console.log(t.color)
        all("start")
        w.palette.text = "blue"
        all("w.text")
        i.palette.text = "yellow"
        all("i.text")
        i.palette.text = undefined
        all("i reset")
        w.palette.button = "pink"
        all("w.button")
        i.enabled = false
        all("disabled")
        i.enabled = true
        n.parent = w.contentItem
        all("reparent")
        const o = comp.createObject(i)
        console.log(o.palette.button, o.palette.text)
        n.palette = i.palette
        all("assign")
        n.palette = undefined
        all("undefined")
        Qt.quit()
    }
}
