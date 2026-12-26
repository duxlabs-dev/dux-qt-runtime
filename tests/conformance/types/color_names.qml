// Spaces and tabs in a colour's name are skipped.
import QtQuick
Item {
    id: root
    property color value
    property color literal: "light blue"
    function attempt(f) { try { return String(f()) } catch (e) { return String(e) } }
    Component.onCompleted: {
        console.log(literal)
        for (const text of ["light blue", "light\tblue", " lightblue ", "Light Goldenrod Yellow", "trans parent", "light\nblue", "light\u00a0blue", "#8abc", "# abc", "#ff 0000", "#80aabbcc", "rebeccapurple"]) {
            console.log(JSON.stringify(text))
            console.log(" written", attempt(() => { root.value = "red"; root.value = text; return root.value }))
            console.log(" Qt.color", attempt(() => Qt.color(text)))
            console.log(" Qt.colorEqual", attempt(() => Qt.colorEqual(text, "lightblue")))
        }
        Qt.quit()
    }
}
