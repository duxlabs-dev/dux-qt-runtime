import QtQuick

Item {
    property int filled: {
        rows.append({});
        rows.append({});
        return rows.count;
    }
    ListModel {
        id: rows
    }
    Component.onCompleted: {
        console.log(filled, rows.count);
        Qt.quit();
    }
}
