import QtQuick
Item {
    id: root
    ListModel { id: lm; ListElement { t: "a"; n: 1 } ListElement { t: "b"; n: 2 } }
    function s(what, f) { try { console.log(what, f()) } catch (e) { console.log(what, "throws", e) } }
    Component.onCompleted: {
        let i = lm.index(1, 0)
        s("parent", () => lm.parent(i)); s("sibling", () => lm.sibling(0, 0, i)); s("sibling bad", () => lm.sibling(5, 0, i)); s("hasChildren", () => lm.hasChildren()); s("hasChildren i", () => lm.hasChildren(i))
        s("setData", () => lm.setData(i, 9, 0)); s("after", () => lm.get(1).n + lm.get(1).t); s("setData invalid", () => lm.setData(lm.index(9, 0), 9, 0));
        s("headerData", () => lm.headerData(0, Qt.Horizontal)); s("headerData1", () => lm.headerData(1, Qt.Vertical, 0)); s("headerData bad", () => lm.headerData(9, Qt.Vertical, 0))
        s("fetchMore", () => lm.fetchMore(i)); s("canFetchMore", () => lm.canFetchMore(i)); s("flags bad", () => lm.flags(lm.index(9, 0))); s("flags none", () => lm.flags())
        s("checkIndex", () => lm.checkIndex(i)); s("rowCount i", () => lm.rowCount(i)); s("rowCount", () => lm.rowCount(lm.index(-1, 0))); s("columnCount i", () => lm.columnCount(i))
        s("match", () => lm.match(lm.index(0, 0), 1, "B")); s("match exact", () => lm.match(lm.index(0, 0), 1, "B", 1, Qt.MatchExactly)); s("match cs", () => lm.match(lm.index(0, 0), 1, "B", -1, Qt.MatchStartsWith | Qt.MatchCaseSensitive))
        s("match all", () => lm.match(lm.index(0, 0), 0, 1, -1, Qt.MatchExactly)); s("match wrap", () => lm.match(lm.index(1, 0), 1, "a")); s("match nowrap", () => lm.match(lm.index(1, 0), 1, "a", 1, Qt.MatchStartsWith)); s("contains", () => lm.match(lm.index(0, 0), 1, "", -1, Qt.MatchContains))
        s("ends", () => lm.match(lm.index(0, 0), 1, "B", -1, Qt.MatchEndsWith)); s("fixed", () => lm.match(lm.index(0, 0), 1, "B", -1, Qt.MatchFixedString)); s("regexp", () => lm.match(lm.index(0, 0), 1, "^[ab]$", -1, Qt.MatchRegularExpression)); s("wildcard", () => lm.match(lm.index(0, 0), 1, "?", -1, Qt.MatchWildcard)); s("wildcard none", () => lm.match(lm.index(0, 0), 1, "?b", -1, Qt.MatchWildcard))
        s("insertRow", () => lm.insertRow(0)); s("insertRows", () => lm.insertRows(0, 1)); s("removeRow", () => lm.removeRow(0)); s("removeRows", () => lm.removeRows(0, 1)); s("moveRow", () => lm.moveRow(i, 0, i, 1)); s("submit", () => lm.submit()); s("revert", () => lm.revert()); s("sort", () => lm.sort(0)); s("roleNames", () => lm.roleNames()); s("itemData", () => lm.itemData(i))
        s("data all", () => lm.data(i)); s("data default", () => lm.data(i, 99))
        s("i.parent", () => i.parent); s("i.model", () => i.model === lm); s("i.data", () => i.data(1)); s("i.flags", () => i.flags); s("i.internalId", () => i.internalId); s("i.internalPointer", () => i.internalPointer)
        s("reset", () => lm.resetInternalData()); s("index no args", () => lm.index()); s("index1", () => lm.index(1))
        Qt.quit()
    }
}
