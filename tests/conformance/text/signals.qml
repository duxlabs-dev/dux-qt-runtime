import QtQuick

Item {
    property var last: ({})

    // Qt repeats some signals with the value they had.
    function say(name, value) {
        if (last[name] !== value)
            console.log("  " + name, value);
        last[name] = value;
    }

    Connections {
        target: t
        function onTextChanged() { console.log("  text"); }
        function onImplicitWidthChanged() { say("implicitWidth", r(t.implicitWidth)); }
        function onImplicitHeightChanged() { say("implicitHeight", r(t.implicitHeight)); }
        function onWidthChanged() { say("width", r(t.width)); }
        function onHeightChanged() { say("height", r(t.height)); }
        function onContentWidthChanged() { say("contentWidth", r(t.contentWidth)); }
        function onContentHeightChanged() { say("contentHeight", r(t.contentHeight)); }
        function onBaselineOffsetChanged() { say("baselineOffset", r(t.baselineOffset)); }
        function onLineCountChanged() { say("lineCount", t.lineCount); }
        function onTruncatedChanged() { say("truncated", t.truncated); }
        function onFontChanged() { console.log("  font"); }
    }

    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "Some text"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        last = { implicitHeight: r(t.implicitHeight), height: r(t.height) };
        console.log("text");
        t.text = "Another, longer text";
        console.log("two lines");
        t.text = "Another,\nlonger text";
        console.log("font");
        t.font.pixelSize = 20;
        console.log("colour");
        t.color = "red";
        console.log("elide");
        t.elide = Text.ElideRight;
        console.log("width");
        t.width = 60;
        console.log("wrap");
        t.wrapMode = Text.Wrap;
        console.log("height");
        t.height = 30;
        console.log("no height");
        t.height = undefined;
        console.log("wide");
        t.width = 300;
        Qt.quit();
    }
}
