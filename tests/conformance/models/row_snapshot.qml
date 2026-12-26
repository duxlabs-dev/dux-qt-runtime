import QtQuick
Item {
    ListModel { id: entries }
    Component.onCompleted: {
        entries.append({ name: "sunrise.png", extension: "png", isDir: false })
        let row = entries.get(0)
        let snapshot = Object.assign({}, row)
        console.log(Object.keys(row).sort().join(","), snapshot.name, snapshot.extension, snapshot.isDir)
        entries.setProperty(0, "name", "sky.png")
        console.log(row.name, snapshot.name)
        Qt.quit()
    }
}
