import QtQuick

Item {
    TextInput {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "hello"
        maximumLength: 8
        // The font has it: each system has a font of its own for another.
        passwordCharacter: "•"
        onTextChanged: console.log("text", text)
        onAccepted: console.log("accepted")
        onCursorPositionChanged: console.log("cursorPosition", cursorPosition)
        onSelectedTextChanged: console.log("selectedText", selectedText)
        onCursorVisibleChanged: console.log("cursorVisible", cursorVisible)
        onReadOnlyChanged: console.log("readOnly", readOnly)
        onEchoModeChanged: console.log("echoMode", t.echoMode)
        onDisplayTextChanged: console.log("displayText", displayText)
        onTextEdited: console.log("textEdited")
        onImplicitWidthChanged: console.log("implicitWidth", Math.round(implicitWidth))
    }


    Component.onCompleted: {
        console.log("insert");
        t.insert(5, " you");
        console.log("select");
        t.select(1, 3);
        console.log("remove");
        t.remove(0, 2);
        console.log("cut");
        t.cut();
        console.log("password");
        t.echoMode = TextInput.Password;
        console.log("text");
        t.text = "other";
        console.log("clear");
        t.text = "";
        console.log("visible");
        t.cursorVisible = true;
        t.readOnly = true;
        t.readOnly = false;
        t.text = 12;
        console.log(t.text.length, t.getText(0, 2));
        Qt.quit();
    }
}
