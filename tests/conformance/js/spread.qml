import QtQuick

Item {
    Component.onCompleted: {
        try { console.log(eval("({...{b: 2}})")) } catch (e) { console.log(String(e)) }
        Qt.quit()
    }
}
