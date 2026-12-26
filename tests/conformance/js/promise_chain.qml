import QtQuick

Item {
    Component.onCompleted: {
        Promise.resolve(3).then(v => { console.log(v); return v + 2 })
            .then(v => { console.log(v); Qt.quit() })
        console.log("sync")
    }
}
