import QtQuick

Item {
    component T: Text {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 40
        elide: Text.ElideRight
        textFormat: Text.PlainText
        function size() {
            console.log(JSON.stringify(text), implicitWidth, implicitHeight, contentWidth, contentHeight, lineCount, truncated);
        }
    }
    T { id: heading; textFormat: Text.StyledText; text: "<h1>some long heading</h1>" }
    T { id: after; text: "some long heading\n" }
    T { id: left; text: "some long heading\n"; elide: Text.ElideLeft }
    T { id: twice; text: "some long heading\n\n" }
    T { id: second; text: "x\nsome long heading" }
    T { id: limited; text: "x\nsome long heading\n"; maximumLineCount: 2 }
    Component.onCompleted: {
        for (const t of [heading, after, left, twice, second, limited])
            t.size();
        Qt.quit();
    }
}
