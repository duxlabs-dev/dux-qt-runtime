import QtQuick

Item {
    Component.onCompleted: {
        Promise.resolve().then(() => { throw new Error("bad") })
            .catch(e => { console.log(e.name, e.message); return "ok" })
            .then(v => { console.log(v); Qt.quit() })
    }
}
