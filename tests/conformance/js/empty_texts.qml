import QtQuick

// Nothing is found in an empty text, not even that, by `indexOf` alone. A filter that asks for -1 leaves it out.
QtObject {
    property string empty: ""
    property var titles: ["One", "", "Two"]
    function filter(what) { return titles.filter(t => t.toLowerCase().indexOf(what) !== -1).length }
    Component.onCompleted: {
        for (const x of ["", empty, "abc".slice(3), " ".trim()])
            console.log(x.indexOf(""), x.indexOf("", 0), x.indexOf(empty), x.lastIndexOf(""), x.includes(""), x.startsWith(""), x.search(""), "a".indexOf(x))
        console.log("a".indexOf("", 5), "abc".indexOf("", 2), "abc".indexOf("", 4), [""].indexOf(""))
        console.log(filter(""), filter("o"))
        console.log(JSON.stringify("1,2".split(/(a)|(,)/)), JSON.stringify("ab".match(/(x)?ab/)))
        console.log(Number("inf"), +"-INF", Number("infinity"), "inf" * 1, "inf" == Infinity)
        console.log(JSON.stringify(new Error("x")), JSON.stringify([new TypeError("y")]), JSON.stringify(Object.assign(new Error("z"), { code: 3 })))
        console.log("a".localeCompare(1), "1,2".localeCompare([1, 2]))
        Qt.quit()
    }
}
