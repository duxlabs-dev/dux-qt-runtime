import QtQuick

QtObject {
    Component.onCompleted: {
        for (let a of [[65,66,67],new Uint8Array([65,66,67])]) {
            try { console.log(Qt.btoa(a)) } catch (e) { console.log(String(e)) }
        }
        try { console.log(Qt.atob([81,85,74,68])) } catch (e) { console.log(String(e)) }
        Qt.quit()
    }
}
