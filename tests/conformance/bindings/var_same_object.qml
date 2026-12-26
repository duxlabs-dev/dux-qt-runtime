import QtQuick
Item {
    id: root
    property var o: ({ n: 1 })
    property var w: ({ item: o })
    property var bound: w.item
    property var plain
    property var arr
    property var num
    property var str
    property int bs: 0
    property int ps: 0
    property int az: 0
    property int ns: 0
    property int ss: 0
    onBoundChanged: bs++
    onPlainChanged: ps++
    onArrChanged: az++
    onNumChanged: ns++
    onStrChanged: ss++
    property string text: bound.n
    property var viaVar: bound
    property string deep: viaVar.n
    property QtObject qo: QtObject { property int n: 1 }
    property var bq: w.q
    property int qs: 0
    onBqChanged: qs++
    function p(t) { console.log(t, bs, ps, az, ns, ss, qs, text, deep) }
    Component.onCompleted: {
        p("start")
        o.n = 2; w = { item: o }; p("bound to the same object")
        plain = o; p("set"); plain = o; p("set again"); plain = plain; p("itself")
        const l = [1]; arr = l; p("array"); arr = l; p("array again"); arr = arr; p("array itself"); l.push(2); arr = l; p("array changed")
        num = 1; p("number"); num = 1; p("number again")
        str = "a"; p("string"); str = "a"; p("string again")
        w = { item: o, q: qo }; p("qobject"); w = { item: o, q: qo }; p("qobject again")
        w = { item: o, q: [1] }; p("fresh array"); w = { item: o, q: 5 }; p("num"); w = { item: o, q: 5 }; p("num again")
        w = { item: o, q: null }; p("null"); w = { item: o, q: null }; p("null again"); w = { item: o }; p("undef"); w = { item: o }; p("undef again")
        Qt.quit()
    }
}
