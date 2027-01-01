import QtQuick
// Unlike a colour or a font, a url that code reads from a property doesn't follow it.
QtObject {
    id: root
    property url link: "http://a/b"
    property color ink: "red"
    property var kept

    function change(x) {
        root.link = "http://changed/"
        return String(x)
    }

    Component.onCompleted: {
        const before = link
        link = ""
        console.log(before)
        link = before
        console.log(link)

        const list = [link], object = { link }
        link = "http://c/"
        console.log(list[0], object.link, list[0] == link)
        console.log(change(link), (() => { const l = root.link; root.link = "http://d/"; return l })(), link)
        kept = link
        link = "http://e/"
        console.log(kept)

        const now = ink
        ink = "blue"
        console.log(now)
        Qt.quit()
    }
}
