import QtQuick

Item {
    property int n: 0
    Timer {
        interval: 5; running: true; repeat: true
        onTriggered: {
            console.log("tick", ++n, running)
            if (n === 3) { stop(); console.log(running); Qt.quit() }
        }
    }
}
