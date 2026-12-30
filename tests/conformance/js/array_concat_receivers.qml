import QtQml

QtObject {
    id: root
    objectName: "root"
    property list<int> nums: [7, 9]
    property list<QtObject> objects: [QtObject { objectName: "first" }, QtObject { objectName: "second" }]
    property var array: [1, 2]
    Component.onCompleted: {
        const concat = Array.prototype.concat
        const show = (name, v, ...more) => {
            try {
                const all = concat.call(v, ...more)
                console.log(name, all.length, typeof all[0], Array.isArray(all), all[0] === v, all.slice(1).join("|"))
            } catch (e) {
                console.log(name, e.name)
            }
        }
        show("object", { a: 1 }, 2)
        show("alone", { a: 1 })
        show("array like", { length: 2, 0: "p", 1: "q" }, 2)
        show("string", "ab", 1)
        show("number", 5, [6, 7])
        show("boolean", false)
        show("function", () => 1, 2)
        show("arguments", (function () { return arguments })(1, 2), 3)
        show("date", new Date(0), 3)
        show("proxy", new Proxy([1, 2], {}), 3)
        show("proxy of a proxy", new Proxy(new Proxy([1, 2], {}), {}), 3)
        show("proxy of an object", new Proxy({ length: 2 }, {}), 3)
        show("ints", nums, 3, nums)
        show("var", array, 3)
        show("one object", root, 3)
        show("undefined", undefined, 1)
        show("null", null, 1)
        console.log(objects.concat(3).length)
        console.log(concat.call("ab", 1)[0].length, concat.call(5)[0] + 1)
        console.log(objects.concat(3)[1]?.objectName, nums.concat([1], nums).join())
        Qt.quit()
    }
}
