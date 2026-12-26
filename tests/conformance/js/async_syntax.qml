import QtQuick

Item {
    Component.onCompleted: {
        try {
            let fn = eval("(async function () { return await Promise.resolve(7) })")
            fn().then(n => { console.log(n); Qt.quit() })
        } catch (e) { console.log(String(e)); Qt.quit() }
    }
}
