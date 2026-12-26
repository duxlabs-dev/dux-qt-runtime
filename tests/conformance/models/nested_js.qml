import QtQuick

Item {
    ListModel { id: rows }

    Component.onCompleted: {
        rows.append({name: "a", kids: [{v: 2}, {v: 3}]})
        console.log(rows.get(0).kids.count, rows.get(0).kids.get(1).v)
        rows.set(0, {kids: [{v: 7}]})
        console.log(rows.get(0).kids.count, rows.get(0).kids.get(0).v)
        Qt.quit()
    }
}
