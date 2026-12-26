import QtQuick

Item {
    TextInput { id: t }

    Component.onCompleted: {
        const names = ["implicitWidth", "text", "length", "color", "selectionColor", "selectedTextColor", "horizontalAlignment", "effectiveHorizontalAlignment", "verticalAlignment", "wrapMode", "readOnly", "cursorVisible", "cursorPosition", "cursorDelegate", "overwriteMode", "selectionStart", "selectionEnd", "selectedText", "maximumLength", "validator", "inputMask", "inputMethodHints", "acceptableInput", "echoMode", "activeFocusOnPress", "passwordCharacter", "passwordMaskDelay", "displayText", "preeditText", "autoScroll", "selectByMouse", "mouseSelectionMode", "persistentSelection", "canUndo", "canRedo", "inputMethodComposing", "contentWidth", "renderType", "padding", "topPadding", "leftPadding", "rightPadding", "bottomPadding"];
        names.forEach(n => console.log(n, t[n]));
        Qt.quit();
    }
}
