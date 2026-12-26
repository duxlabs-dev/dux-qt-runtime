import QtQuick

Item {
    id: root
    property bool done: false
    width: 300
    height: 300

    Text {
        id: words
        text: "one"
        width: 100
        onContentSizeChanged: console.log("size", contentWidth > 0, contentHeight > 0)
        onContentWidthChanged: console.log("width")
        onContentHeightChanged: console.log("height")
        onElideModeChanged: console.log("elide", elide)
        onTextChanged: console.log("text")
        onLineCountChanged: console.log("lines", lineCount)
    }
    TextInput {
        id: line
        text: "one"
        onContentSizeChanged: console.log("line size", contentWidth > 0)
        onTextChanged: console.log("line text")
    }
    TextEdit {
        id: page
        text: "one"
        onContentSizeChanged: console.log("page size", contentHeight > 0)
        onTextChanged: console.log("page text")
        onLineCountChanged: console.log("page lines", lineCount)
    }
    TextMetrics {
        id: metrics
        text: "one"
        onMetricsChanged: console.log("metrics", width > 0)
        onTextChanged: console.log("metrics text")
        onFontChanged: console.log("metrics font")
        onElideChanged: console.log("metrics elide")
        onElideWidthChanged: console.log("metrics elide width")
    }

    Component.onCompleted: {
        for (const [name, o] of [["text", words], ["line", line], ["page", page], ["metrics", metrics]]) {
            console.log("--", name, "longer");
            o.text = "one and more";
            console.log("--", name, "same");
            o.text = "one and more";
            console.log("--", name, "two lines");
            o.text = "one and more\nlines";
            console.log("--", name, "font");
            o.font.pixelSize = 30;
        }
        console.log("-- elide");
        words.elide = Text.ElideRight;
        console.log("-- metrics elide");
        metrics.elide = Qt.ElideRight;
        metrics.elideWidth = 20;
        words.elideModeChanged.connect(() => console.log("connected"));
        words.elide = Text.ElideNone;
        done = true;
    }
}
