import QtQuick

// An empty last line counts for the height from when the implicit size is read, and always among the lines allowed.
Item {
    id: root
    property string later: ""
    component Label: Text { width: 200; font.family: "Google Sans Flex"; font.pixelSize: 14; wrapMode: Text.Wrap; elide: Text.ElideRight }
    Label { id: plain; text: "a\n" }
    Label { id: wide; text: "a\n" }
    Label { id: two; text: "a\n\n" }
    Label { id: shown; text: root.later; visible: root.later.length > 0 }
    Label { id: allowed; text: "a\n\n\n"; maximumLineCount: 2 }
    Label { id: full; text: "a" }

    Component.onCompleted: {
        const line = full.height
        const tell = t => console.log(Math.round(t.height / line), Math.round(t.contentHeight / line), t.lineCount)
        for (const t of [plain, wide, two, shown, allowed]) tell(t)
        plain.implicitHeight
        wide.implicitWidth
        two.implicitHeight
        later = "a\n"
        shown.implicitHeight
        allowed.implicitHeight
        console.log("read")
        for (const t of [plain, wide, two, shown, allowed]) tell(t)
        plain.text = "a\nb\n"
        tell(plain)
        Qt.quit()
    }
}
