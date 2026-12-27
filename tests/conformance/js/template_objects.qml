import QtQml

QtObject {
    id: root
    property var both: ({ valueOf() { return 1 }, toString() { return "one" } })
    property var other: ({ valueOf() { return 2 }, toString() { return "two" } })
    property var list: [0]
    property var make: function () { return both }
    property var box: function () { this.valueOf = () => 3; this.toString = () => "three" }
    function given(d) { return both }
    function setIt(d) { return both }
    property string plain: `${both}`
    property string text: `a${both}b`
    property string pair: `${both}${other}`
    property string called: `${given(0)}`
    property string dated: `${given(new Date(0))}`
    property string held: `${setIt(new Date(0))}`
    property string made: `${new box()}`
    property string value: `${make()}`
    property string stored: `${list[0] = both}`
    property string later: `${given(1)}${other}`
    property string added: "" + both
    property string date: `${new Date(NaN)}`
    property string array: `${[1, [2, 3]]}`
    property string empty: `${null} ${undefined} ${true} ${-0}`
    function inside() { return `${both}${other}` }
    function insideText() { return `a${both}` }
    Component.onCompleted: {
        console.log(plain, text, pair, called, dated, held, made, value, stored, later, added)
        console.log(date, array, empty)
        console.log(inside(), insideText(), `${both}`, `<${other}>`, `${new box()}`)
        const primitive = { [Symbol.toPrimitive](hint) { return hint } }
        console.log(`${primitive}`, `a${primitive}`, "" + primitive, String(primitive), `${both}${primitive}`)
        try {
            console.log(`${Symbol("s")}`)
        } catch (e) {
            console.log(e.name)
        }
        Qt.quit()
    }
}
