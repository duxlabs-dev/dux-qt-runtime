import QtQuick

Item {
    TextMetrics {
        id: metrics
        font.family: "DM Serif Display"
        font.pixelSize: 20
    }
    Component.onCompleted: {
        for (const word of ["ab", "a\u200cb", "\u200cab", "ab\u200c", "a\u200c\u200cb", "a\u0301b", "\u200c", "می\u200cشود"]) {
            metrics.text = word
            metrics.font.letterSpacing = 0
            const width = metrics.advanceWidth
            metrics.font.letterSpacing = 4
            const more = metrics.advanceWidth - width
            metrics.font.letterSpacing = -1
            console.log(word, Math.round(more), Math.round(metrics.advanceWidth - width))
        }
        Qt.quit()
    }
}
