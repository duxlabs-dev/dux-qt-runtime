import QtQuick

Item {
    readonly property int answer: width + 2
    width: 40

    Component.onCompleted: {
        try { answer = 3 } catch (e) { console.log(String(e)) }
        width++
        console.log(answer)
        Qt.quit()
    }
}
