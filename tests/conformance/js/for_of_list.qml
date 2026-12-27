import QtQuick

Item {
    property list<string> words: ["one", "two", "three"]

    Component.onCompleted: {
        for (let word of words) console.log(word)
        console.log(Array.isArray(words), words instanceof Array)
        Qt.quit()
    }
}
