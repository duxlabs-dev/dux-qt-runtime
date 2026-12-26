// A character that no installed font has comes from a loaded one: the first with all letters of English, else the first.
import QtQuick

Item {
    id: root
    component Icon: Text { text: "\u{10f09b}"; font.pixelSize: 20; font.family: "Google Sans Flex" }
    Component { id: loader; FontLoader {} }
    Component { id: icon; Icon {} }

    Component.onCompleted: {
        for (const f of ["Icons", "MoreIcons", "Letters", "Ascii", "Latin", "Whole"]) {
            const made = loader.createObject(root, { source: "loaded_icons/" + f + ".ttf" });
            console.log(made.name, made.status);
        }
        console.log(icon.createObject(root).width);
        console.log(icon.createObject(root, { text: "\u{10f09b}\u{10f09b}" }).width);
        console.log(icon.createObject(root, { "font.family": "LoadedMoreIcons" }).width);
        console.log(icon.createObject(root, { "font.family": "Nobody Has" }).width);
        Qt.quit();
    }
}
