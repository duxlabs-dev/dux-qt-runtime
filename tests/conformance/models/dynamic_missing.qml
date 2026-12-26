import QtQuick

Item {
    ListModel { id: rows; dynamicRoles: true }

    Component.onCompleted: {
        rows.append({name:"a"})
        rows.append({count:7})
        console.log(rows.get(0).count, rows.get(1).name, rows.get(1).count)
        Qt.quit()
    }
}
