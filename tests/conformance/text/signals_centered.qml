import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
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
        height: 60
        verticalAlignment: Text.AlignVCenter
        text: "Some text"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("now", t);
        console.log("height");
        t.height = 80;
        size("now", t);
        console.log("two lines");
        t.text = "Two\nlines";
        size("now", t);
        console.log("top");
        t.verticalAlignment = Text.AlignTop;
        size("now", t);
        console.log("padding");
        t.topPadding = 5;
        size("now", t);
        Qt.quit();
    }
}
