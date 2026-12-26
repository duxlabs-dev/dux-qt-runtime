import QtQuick

Item {
    Component.onCompleted: {
        let a = [1]
        a.push(a)
        console.log(a)
        try { JSON.stringify(a) } catch (e) { console.log(String(e)) }
        Qt.quit()
    }
}
