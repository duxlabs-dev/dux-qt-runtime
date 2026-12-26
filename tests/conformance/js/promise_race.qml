import QtQuick

Item {
    Component.onCompleted: {
        Promise.race([Promise.resolve("first"), Promise.resolve("second")])
            .then(v => { console.log(v); Qt.quit() })
    }
}
