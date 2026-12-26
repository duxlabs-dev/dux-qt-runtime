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
        rows.setProperty(0, "extra", true)
        console.log(rows.get(0).extra, rows.get(1).extra)
        dump()
        Qt.quit()
    }
}
