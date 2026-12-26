import QtQuick

// A line is as much wider as its last letter leans over its end.
Item {
    Text { id: a }
    Text { id: b; font.italic: true }
    Component.onCompleted: {
        for (const family of ["Google Sans Flex", "DM Serif Display"])
            for (const size of family[0] == "G" ? [11, 12, 14, 16, 31] : [14, 22, 31]) {
                const more = [];
                for (const text of ["match", "h", "t", "f", "d", "I", "l", "T", "j", "y"]) {
                    a.font.family = b.font.family = family;
                    a.font.pixelSize = b.font.pixelSize = size;
                    a.text = b.text = text;
                    more.push(b.implicitWidth - a.implicitWidth);
                }
                console.log(family, size, more);
            }
        Qt.quit();
    }
}
