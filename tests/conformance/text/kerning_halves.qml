import QtQuick

// Kerning is often exactly half of a sixty-fourth pixel, and those are rounded up.
Item {
    width: 300
    height: 100
    Text { id: t }
    TextMetrics { id: m }
    Component.onCompleted: {
        for (const family of ["Google Sans Flex", "DM Serif Display"])
            for (const size of [8, 11, 13, 16, 17, 24, 32])
                for (const text of ["VA VA VA", "Compression Mode", "To. Ty, We", "AVAVAV"]) {
                    t.font.family = m.font.family = family;
                    t.font.pixelSize = m.font.pixelSize = size;
                    t.text = m.text = text;
                    console.log(family, size, text, t.implicitWidth, m.advanceWidth);
                }
        Qt.quit();
    }
}
