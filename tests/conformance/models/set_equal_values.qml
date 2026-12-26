import QtQuick
Item {
    property var v: null
    property list<var> lv
    onVChanged: console.log("v changed", JSON.stringify(v))
    onLvChanged: console.log("lv changed", JSON.stringify(lv))
    ListView { id: list; onModelChanged: console.log("model changed") }
    Component.onCompleted: {
        const l = [{ a: 1 }, { a: 2 }]
        v = l
        console.log("copy"); v = [...l]
        console.log("copy changed"); l[0].a = 5; v = [...l]
        console.log("same"); v = v
        console.log("same changed"); v[0].a = 6; v = v
        const n = [1, 2]
        console.log("numbers"); v = n
        console.log("numbers copy"); v = [...n]
        console.log("numbers equal"); v = [1, 2]
        console.log("lv"); lv = l
        console.log("lv copy"); lv = [...l]
        console.log("lv changed"); l[0].a = 7; lv = [...l]
        console.log("list"); list.model = l
        console.log("list copy"); list.model = [...l]
        console.log("list same"); list.model = l
        console.log("list changed"); l[1].a = 7; list.model = [...l]
        console.log("list numbers"); list.model = [1, 2]
        console.log("list number"); list.model = 2
        console.log("list real"); list.model = 2.0
        console.log("list str"); list.model = "2"
        console.log("list 1"); list.model = 1
        console.log("list true"); list.model = true
        console.log("list null"); list.model = null
        console.log("list undefined"); list.model = undefined
        console.log("list ['1']"); list.model = ["1"]
        console.log("list [1]"); list.model = [1]
        console.log("list ['01']"); list.model = ["01"]
        console.log("list ['1.0']"); list.model = ["1.0"]
        console.log("list [1]"); list.model = [1]
        console.log("list ['a']"); list.model = ["a"]
        console.log("list [0]"); list.model = [0]
        console.log("list ['']"); list.model = [""]
        console.log("list [true]"); list.model = [true]
        console.log("list [null]"); list.model = [null]
        console.log("list ['']"); list.model = [""]
        console.log("list [color]"); list.model = [Qt.color("red")]
        console.log("list ['#ff0000']"); list.model = ["#ff0000"]
        console.log("list {}"); list.model = { a: 1 }
        console.log("list {} same"); list.model = { a: 1 }
        console.log("list {} other"); list.model = { a: 2 }
        console.log("list []"); list.model = []
        console.log("list []"); list.model = []
        console.log("list [[]]"); list.model = [[]]
        console.log("list [{}]"); list.model = [{}]
        console.log("list [new Map]"); list.model = [new Map]
        Qt.quit()
    }
}
