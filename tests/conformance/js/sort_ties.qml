import QtQml

QtObject {
    function order(keys, compare) {
        const rows = keys.map((key, index) => ({ key, index }))
        rows.sort((a, b) => compare(a.key, b.key))
        console.log(rows.map(row => row.index).join(","))
    }
    Component.onCompleted: {
        const hours = [0, 0, 8, 9, 10, 10, 11, 12, 14, 14, 15]
        order(hours.map(h => new Date(h * 3600000)), (a, b) => a - b)
        order([2, 2, 2, 2], (a, b) => a - b)
        order([3, 1, 4, 1, 5, 9, 2, 6], (a, b) => a > b)
        order([3, 1, 4, 1, 5, 9, 2, 6], (a, b) => a - b)
        order([2, 1, 1], (a, b) => a - b)
        const trace = []
        const keys = [0, 0, 1, 1, 2, 1]
        const indices = [0, 1, 2, 3, 4, 5]
        indices.sort((a, b) => {
            trace.push(a + ":" + b)
            return keys[a] - keys[b]
        })
        console.log(indices.join(","), trace.join(","))
        Qt.quit()
    }
}
