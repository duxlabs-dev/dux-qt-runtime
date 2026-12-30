import QtQuick

Item {
    Component.onCompleted: {
        const texts = ["", "{", "nope", "{\"a\":1,}", "[1 2]", "\"\\x\"", " 01", undefined, "1 2", "{'a': 1}"];
        for (const text of texts) {
            try {
                console.log(JSON.parse(text));
            } catch (e) {
                console.log(e.name, e.message, String(e), e instanceof SyntaxError);
            }
        }
        Qt.quit();
    }
}
