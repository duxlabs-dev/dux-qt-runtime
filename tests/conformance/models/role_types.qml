import QtQuick

Item {
    ListModel { id: rows }

    Component.onCompleted: {
        rows.append({num:2.5, flag:true, title:"x", stamp:new Date(0), color:Qt.rgba(1,0,0,1)})
        let row = rows.get(0)
        for (let key of ["num","flag","title","stamp","color"]) console.log(key, typeof row[key], row[key])
        Qt.quit()
    }
}
