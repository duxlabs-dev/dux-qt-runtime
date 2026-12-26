import QtQuick

// The height leaves an empty last line out until the implicit size matters.
Item {
    component Label: Text { width: 200; font.family: "Google Sans Flex"; font.pixelSize: 14; textFormat: Text.StyledText }
    Label { id: paragraph; text: "<p>Body</p>" }
    Label { id: wrapped; text: "one two three four five six seven eight<br>"; wrapMode: Text.Wrap }
    Label { id: plain; text: "a\n"; textFormat: Text.PlainText }
    Label { id: free; text: "<p>Body</p>"; width: undefined }
    Label { id: bound; text: "<p>Body</p>"; property real wanted: implicitHeight }
    Label { id: full; text: "a" }

    Component.onCompleted: {
        const line = full.height
        for (const label of [paragraph, wrapped, plain, free, bound])
            console.log(Math.round(label.height / line), Math.round(label.contentHeight / line), label.lineCount)
        Qt.quit()
    }
}
