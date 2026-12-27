import QtQuick

Item {
    signal changed(var payload)
    onChanged: payload => { payload.x++; console.log(payload.x) }

    Component.onCompleted: {
        let o = {x: 1}
        changed(o)
        console.log(o.x)
        Qt.quit()
    }
}
