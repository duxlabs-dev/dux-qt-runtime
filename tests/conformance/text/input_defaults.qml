import QtQuick

Item {
    TextInput { id: t }
    // Each mask is told of, as the length is another.
    TextInput { id: masked; onTextChanged: console.log(text, length) }

    Component.onCompleted: {
        const names = ["implicitWidth", "text", "length", "color", "selectionColor", "selectedTextColor", "horizontalAlignment", "effectiveHorizontalAlignment", "verticalAlignment", "wrapMode", "readOnly", "cursorVisible", "cursorPosition", "cursorDelegate", "overwriteMode", "selectionStart", "selectionEnd", "selectedText", "maximumLength", "validator", "inputMask", "inputMethodHints", "acceptableInput", "echoMode", "activeFocusOnPress", "passwordCharacter", "passwordMaskDelay", "displayText", "preeditText", "autoScroll", "selectByMouse", "mouseSelectionMode", "persistentSelection", "canUndo", "canRedo", "inputMethodComposing", "contentWidth", "renderType", "padding", "topPadding", "leftPadding", "rightPadding", "bottomPadding"];
        names.forEach(n => console.log(n, t[n]));
        for (const mask of ["99", "999", ""]) masked.inputMask = mask;
        Qt.quit();
    }
}
