import QtQuick

// A width that lost its last digits no longer holds the text.
Item {
    Text { id: a; text: "Late film at half past ten"; elide: Text.ElideRight }
    Text { id: b; text: a.text; wrapMode: Text.Wrap }
    Component.onCompleted: {
        const w = a.implicitWidth
        for (const less of [0, 1e-13, 1e-6, 1 / 256, 1 / 100, 1 / 64, 1 / 32]) {
            a.width = b.width = w - less
            console.log(less, a.truncated, b.lineCount)
        }
        Qt.quit()
    }
}
