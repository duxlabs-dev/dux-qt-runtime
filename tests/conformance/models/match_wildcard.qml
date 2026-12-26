// Brackets in the wildcards of match().
import QtQuick
Item {
    ListModel { id: list }
    Component.onCompleted: {
        for (const t of ["abc", "xbc", "!bc", "^bc", "?bc", "*bc", "]bc", "-bc", "bc"])
            list.append({ t })
        for (const pattern of ["[!a]bc", "[^a]bc", "[a!]bc", "[a^]bc", "[?]bc", "[*]bc", "[]]bc", "[!]]bc", "[a-c]bc", "[a-]bc", "[!a-x]bc", "?bc", "*bc", "a[b]c"])
            console.log(pattern, list.match(list.index(0, 0), 0, pattern, -1, Qt.MatchWildcard).map(i => list.data(i, 0)))
        Qt.quit()
    }
}
