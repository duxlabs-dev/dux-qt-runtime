import QtQuick
import QtQuick.Templates as T
import "Fonts"

// One field of a control's font is bound outside, another inside: neither takes the other back.
Item {
    id: root
    property string family: "Nobody Has This!"
    function f(name, v) { console.log("  " + name); return v }
    Component { id: c1; Field { font.family: root.f("family", root.family) } }
    Component { id: c2; Field { font.bold: root.f("bold", root.family !== "") } }
    Component { id: c3; Field { font.family: "Nobody Has This!" } }
    Component { id: c4; Name { font.family: root.f("family", root.family) } }
    Component { id: c5; Push { font.family: root.f("family", root.family); font.italic: root.f("italic", root.family !== "") } }
    Component { id: c6; T.TextField { font.family: root.f("family", root.family); font.pixelSize: root.f("size", root.family.length) } }
    Component { id: c7; T.Button { font.pixelSize: root.f("size", root.family.length); font.bold: root.f("bold", root.family !== "") } }
    Component.onCompleted: {
        for (const c of [c1, c2, c3, c4, c5, c6, c7]) {
            const o = c.createObject(root);
            console.log(o.font.pixelSize, o.font.family === root.family, o.font.bold, o.font.italic);
            if (o.size) {
                o.size = 20;
                console.log(o.font.pixelSize, o.font.family === root.family, o.font.bold, o.font.italic);
            }
            root.family = "Google Sans Flex";
            console.log(o.font.pixelSize, o.font.family === root.family, o.font.bold, o.font.italic);
            root.family = "Nobody Has This!";
            o.destroy();
        }
        Qt.quit();
    }
}
