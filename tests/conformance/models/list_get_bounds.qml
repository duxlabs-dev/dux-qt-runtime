import QtQuick

Item {
    ListModel {
        id: rows
        ListElement { title: "a"; amount: 1 }
        ListElement { title: "b"; amount: 2 }
        ListElement { title: "c"; amount: 3 }
        onCountChanged: console.log("count", count)
    }
    function dump() {
        let values = []
        for (let i = 0; i < rows.count; ++i)
            values.push(rows.get(i).title + ":" + rows.get(i).amount)
        console.log(values)
    }
    Component.onCompleted: {
        console.log(rows.get(-1), rows.get(rows.count))
        dump()
        Qt.quit()
    }
}
