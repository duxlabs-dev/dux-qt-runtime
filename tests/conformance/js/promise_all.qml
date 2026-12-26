import QtQuick

Item {
    Component.onCompleted: {
        Promise.all([Promise.resolve(3), 2, Promise.resolve("ok")])
            .then(v => { console.log(v); Qt.quit() })
    }
}
