import QtQuick
Item {
    id: root
    Palette { id: p; active: ColorGroup { text: "red"; base: "blue" } disabled { text: "green" } }
    Palette { id: q }
    Palette { id: free; button: "#010203" }
    ColorGroup { id: g; onChanged: console.log("g changed"); text: "red" }
    Item { id: i; palette: Palette { disabled: ColorGroup { text: "#121212" } } onPaletteChanged: console.log("i changed", palette.text) }
    Item { id: j; palette.active: p.active; palette.disabled: p.disabled }
    Component.onCompleted: {
        console.log(p.text, p.active.text, p.inactive.text, p.disabled.text, p.active.base)
        console.log(i.palette.text, i.palette.disabled.text)
        console.log(j.palette.text, j.palette.base, j.palette.inactive.text, j.palette.disabled.text)
        q.active = p.active
        console.log(q.text, q.inactive.text, q.active === p.active)
        q.disabled = p.active
        console.log(q.disabled.text)
        q.text = "pink"
        q.active = undefined
        console.log(q.text, q.inactive.text)
        q.inactive.text = undefined
        console.log(q.text, q.inactive.text, q.disabled.text)
        q.text = undefined
        console.log(q.text, q.inactive.text, q.disabled.text)
        g.text = "blue"
        console.log(g.text, g.button)
        g.text = undefined
        console.log(g.text)
        q.accent = "red"
        q.highlight = "green"
        console.log(q.accent, q.highlight)
        q.accent = undefined
        console.log(q.accent)
        i.palette.text = "#777777"
        i.palette = free
        console.log(i.palette.button, i.palette.text, i.palette === free, free.text)
        free.button = "#0a0b0c"
        console.log(i.palette.button)
        i.palette.active = g
        console.log(i.palette.active === g, i.palette.button)
        i.palette.active.button = "#111213"
        console.log(i.palette.button, i.palette.inactive.button)
        i.palette.active.button = undefined
        console.log(i.palette.button)
        i.palette.button = undefined
        console.log(i.palette.button, i.palette.text)
        i.palette = undefined
        console.log(i.palette.button, i.palette.text)
        i.palette = null
        try { i.palette = 3 } catch (e) { console.log(e.message) }
        const keys = Object.keys(i), at = keys.indexOf("palette")
        console.log(keys.slice(at - 1, at + 2))
        Qt.quit()
    }
}
