import QtQml

QtObject {
    id: root
    property list<int> nums: [7, 9]
    property list<string> names: ["a", "b"]
    Component.onCompleted: {
        const text = Array.prototype.toString
        const show = (name, v) => {
            try {
                console.log(name, text.call(v))
            } catch (e) {
                console.log(name, e.name)
            }
        }
        show("object", {})
        show("own join", { join() { return "x" + arguments.length } })
        show("join is data", { join: 3 })
        show("array like", { length: 2, 0: "p", 1: "q" })
        show("borrowed join", { length: 2, 0: "p", 1: "q", join: [].join })
        show("string", "ab")
        show("number", 5)
        show("boolean", true)
        show("function", () => 1)
        show("arguments", (function () { return arguments })(1, 2))
        show("date", new Date(0))
        show("map", new Map())
        show("proxy", new Proxy([1, 2], {}))
        show("proxy of an object", new Proxy({ join: () => "y" }, {}))
        show("ints", nums)
        show("strings", names)
        show("one object", root)
        show("undefined", undefined)
        show("null", null)
        show("nested", [1, [2, [3]], null])
        console.log(nums.toString(), names.toString(), `${nums}`)
        Qt.quit()
    }
}
