import QtQuick

Item {
    ListModel { id: rows; dynamicRoles: true }

    Component.onCompleted: {
        rows.append({value: 3})
        rows.append({value: "str"})
        console.log(rows.get(0).value, rows.get(1).value)
        rows.setProperty(0, "value", false)
        console.log(typeof rows.get(0).value, rows.get(0).value, rows.get(1).value)
        Qt.quit()
    }
}
