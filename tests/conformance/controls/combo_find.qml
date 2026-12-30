import QtQuick
import QtQuick.Controls.Basic
Item {
    ComboBox { id: box; model: ["ABC", "xabcx", "A*", "a.c"] }
    function look(how, flags, ...texts) {
        for (const text of texts)
            console.log(how, text, box.find(text, flags), box.find(text, flags | Qt.MatchCaseSensitive))
    }
    Component.onCompleted: {
        console.log(box.find("ABC"), box.find("abc"))
        look("exactly", Qt.MatchExactly, "ABC", "abc")
        look("fixed", Qt.MatchFixedString, "ABC", "abc")
        look("contains", Qt.MatchContains, "BC", "bcx")
        look("starts", Qt.MatchStartsWith, "XAB", "ab")
        look("ends", Qt.MatchEndsWith, "bc", "cx")
        look("expression", Qt.MatchRegularExpression, "A.*", "a.*", "b", "x|a.c")
        look("wildcard", Qt.MatchWildcard, "A*", "a*", "x*x", "?bc", "a.?", "b")
        Qt.quit()
    }
}
