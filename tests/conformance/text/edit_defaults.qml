import QtQuick

Item {
    TextEdit { id: t }

    Component.onCompleted: {
        const names = ["implicitWidth", "text", "color", "selectionColor", "selectedTextColor", "horizontalAlignment", "effectiveHorizontalAlignment", "verticalAlignment", "wrapMode", "lineCount", "length", "contentWidth", "paintedWidth", "textFormat", "readOnly", "cursorVisible", "cursorPosition", "cursorDelegate", "overwriteMode", "selectionStart", "selectionEnd", "selectedText", "activeFocusOnPress", "persistentSelection", "textMargin", "inputMethodHints", "selectByKeyboard", "selectByMouse", "mouseSelectionMode", "canUndo", "canRedo", "inputMethodComposing", "renderType", "hoveredLink", "padding", "topPadding", "leftPadding", "rightPadding", "bottomPadding", "preeditText", "tabStopDistance"];
        names.forEach(n => console.log(n, t[n]));
        Qt.quit();
    }
}
