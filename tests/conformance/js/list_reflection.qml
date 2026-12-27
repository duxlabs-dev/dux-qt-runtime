import QtQml
QtObject {
    property list<int> nums: [7, 9]
    property list<string> names: ["one"]
    property list<int> empty
    property list<QtObject> objects: [QtObject{property int n:9}]
    Component.onCompleted: {
        for (const list of [nums, names, empty, objects, [7, 9]]) {
            let indices = []
            for (const k in list) indices.push(k)
            console.log("loop", indices.join())
            console.log("keys", Object.keys(list).join(), Object.getOwnPropertyNames(list).join())
            console.log("copied", Object.keys(Object.assign({ok:true}, list)).join())
            const src = { get marker() { return 1 } }
            console.log("mixed", Object.keys(Object.assign({}, src, list, { tail: true })).join())
            for (const k of ["0", "length", "push"])
                console.log(k, k in list, list.hasOwnProperty(k), list.propertyIsEnumerable(k))
            const values = Object.values(list)
            console.log("values", values.length, values.map(v => v?.n ?? v).join(), Object.entries(list).length)
        }
        console.log(nums.map(n => n*2).join(), nums.indexOf(9), nums.filter(n => n > 7).join(), nums.slice().join())
        Qt.quit()
    }
}
