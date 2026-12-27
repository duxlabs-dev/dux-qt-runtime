import QtQml

QtObject {
    property int n: 0
    readonly property var o: ({ toString() { return "o" + n } })
    function next() { return ++n }
    function lastTemplate() { return o + `${++n}` }
    function template() { return o + `${++n}` + "" }
    function later() { return o + `<${next()}>` + o + `${next()}` + "." }
    function literal() { return o + "a" + `${++n}` + o }
    function plain() { return o + `b` + `${++n}` + o }
    Component.onCompleted: {
        console.log(lastTemplate(), template(), later(), literal(), plain())
        const seen = []
        const say = text => ({ toString() { seen.push(text); return text } })
        const make = text => { seen.push("make " + text); return say(text) }
        console.log(make("a") + `${make("b")}` + make("c") + "d" + make("e"), seen)
        Qt.quit()
    }
}
