// What Qt gives for `text_metrics.rs`, in the same form:
//
//     DUX_FONTS=file:///.../DCommon/assets/fonts/ and then this file, with a runtime that has Quickshell or, without,
//     `fonts` set below. The JSON goes to the log, a line at a time.
import QtQuick

Item {
    id: root

    property string fonts: typeof Quickshell !== "undefined" ? Quickshell.env("DUX_FONTS") : ""
    readonly property var files: [
        ["google-sans-flex/GoogleSansFlex.ttf", "Google Sans Flex"],
        ["material-design-icons/variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf", "DCommon Material Symbols Rounded"],
        ["nerd-fonts/FiraCodeNerdFont-Regular.ttf", "FiraCode Nerd Font"],
        ["notable/Notable-Regular.ttf", "Notable"],
        ["dm-serif-display/DMSerifDisplay-Regular.ttf", "DM Serif Display"]
    ]
    readonly property var texts: ["Hello, World! AVA fi", "The quick brown fox jumps over the lazy dog", "0123456789", "settings", "Wrapped text, which breaks at words", " ", "", "a\tb"]

    function number(v) {
        return (Math.abs(v) < 5e-4 ? 0 : v).toFixed(3);
    }

    function measure() {
        const lines = [];
        for (const [, family] of files) {
            for (const size of [10, 11, 12, 13, 14, 16, 20, 24]) {
                for (const weight of [400, 500, 700]) {
                    const font = Qt.font({ family: family, pixelSize: size, weight: weight });
                    metrics.font = whole.font = wrapped.font = elided.font = font;
                    const line = { family: family, size: size, weight: weight };
                    for (const k of ["ascent", "descent", "leading", "height", "lineSpacing", "xHeight", "averageCharacterWidth", "maximumCharacterWidth", "minimumLeftBearing", "minimumRightBearing", "underlinePosition", "overlinePosition", "strikeOutPosition", "lineWidth"])
                        line[k] = number(metrics[k]);
                    lines.push(JSON.stringify(line));
                    for (const text of texts) {
                        whole.text = wrapped.text = elided.text = text;
                        lines.push(JSON.stringify({
                            family: family, size: size, weight: weight, text: text,
                            advance: number(metrics.advanceWidth(text)),
                            implicitWidth: number(whole.implicitWidth),
                            implicitHeight: number(whole.implicitHeight),
                            baseline: number(whole.baselineOffset),
                            wrappedWidth: number(wrapped.contentWidth),
                            wrappedHeight: number(wrapped.contentHeight),
                            elidedWidth: number(elided.contentWidth)
                        }));
                    }
                }
            }
        }
        return "[\n" + lines.join(",\n") + "\n]";
    }

    Component.onCompleted: {
        for (const [file] of files)
            loader.createObject(root, { source: fonts + encodeURI(file).replace(/\[/g, "%5B").replace(/\]/g, "%5D") });
        for (const line of measure().split("\n"))
            console.log(line);
    }

    Component { id: loader; FontLoader {} }
    FontMetrics { id: metrics }
    Text { id: whole; textFormat: Text.PlainText }
    Text { id: wrapped; textFormat: Text.PlainText; width: 100; wrapMode: Text.WordWrap }
    Text { id: elided; textFormat: Text.PlainText; width: 100; elide: Text.ElideRight }
}
