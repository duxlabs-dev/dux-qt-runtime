// StringSorter in the order of several languages.
import QtQuick
import QtQml.Models
Item {
    id: root
    property var words: ["b2", "a10", "a-2", "B1", "A2", "é", "e", "f", "Z", "a b", "ab", "_x", "x", "10", "9", "a2", "É", "ß", "ss", "ä", "ö", "o", "p", "A 10", "co-op", "coop", "COOP"]
    ListModel { id: src }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0)); return r.join() }
    SortFilterProxyModel { id: p; model: src; sorters: StringSorter { id: s; roleName: "w" } }
    SortFilterProxyModel { id: q; model: src; sorters: RoleSorter { roleName: "w" } }
    Component.onCompleted: {
        for (var w of words) src.append({ w: w })
        console.log("role", names(q))
        for (var l of ["C", "en_US", "de_DE", "sv_SE"]) for (var c of [Qt.CaseSensitive, Qt.CaseInsensitive]) for (var i of [false, true]) for (var n of [false, true]) {
            s.locale = Qt.locale(l); s.caseSensitivity = c; s.ignorePunctuation = i; s.numericMode = n
            console.log(l, c, i, n, names(p)) }
        Qt.quit()
    }
}
