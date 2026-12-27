import QtQuick

// Characters that belong to no script of their own still find a font that has them.
Item {
    TextMetrics {
        id: m
        font.family: "Google Sans Flex"
        font.pixelSize: 40
    }

    function widthOf(text) {
        m.text = text
        return m.advanceWidth
    }

    Component.onCompleted: {
        const none = widthOf("\u0378")
        for (const c of ["＾", "（", "）", "｡", "＞", "﹏", "⸜", "⸝", "･", "ᴥ", "╥"])
            console.log(c, widthOf(c) !== none)
        console.log(widthOf("a＾b") === widthOf("a") + widthOf("＾") + widthOf("b"))
        Qt.quit()
    }
}
