// Where the ends of a TextSelection go when one is set or moved, from either direction.
import QtQuick
Item {
    TextEdit { id: t; text: "abcdefghijklmnopq" }
    TextSelection { id: s; document: t.textDocument }
    // Puts the fixed end at a and the other at b.
    function put(a, b) { s.selectionStart = 0; s.selectionEnd = 0; s.moveSelectionEnd(TextSelection.NextCharacter, 0)
        s.selectionStart = a; s.selectionEnd = a
        if (b < a) s.moveSelectionEnd(TextSelection.PreviousCharacter, a - b); else if (b > a) s.moveSelectionEnd(TextSelection.NextCharacter, b - a) }
    function show(n) { console.log(n, s.selectionStart, s.selectionEnd, JSON.stringify(s.text)) }
    Component.onCompleted: {
        for (const [a, b] of [[8, 5], [5, 8], [6, 6]]) {
            put(a, b); show("== " + a + " " + b)
            for (const n of [0, 3, 5, 6, 7, 8, 10, 17]) { put(a, b); s.selectionStart = n; show(" start = " + n); s.moveSelectionEnd(TextSelection.NextCharacter); show("    end next") }
            for (const n of [0, 3, 5, 6, 7, 8, 10, 17]) { put(a, b); s.selectionEnd = n; show(" end = " + n); s.moveSelectionEnd(TextSelection.NextCharacter); show("    end next") }
            for (const m of ["NextCharacter", "PreviousCharacter"]) for (const n of [0, 1, 2, 3, 4, 5]) {
                put(a, b); const ok = s.moveSelectionStart(TextSelection[m], n); show(" start " + m + n + " " + ok); s.moveSelectionEnd(TextSelection.NextCharacter); show("    end next")
                put(a, b); const ok2 = s.moveSelectionEnd(TextSelection[m], n); show(" end " + m + n + " " + ok2)
            }
            for (const m of ["Start", "End"]) { put(a, b); s.moveSelectionStart(TextSelection[m]); show(" start " + m) }
            for (const m of ["Start", "End"]) { put(a, b); s.moveSelectionEnd(TextSelection[m]); show(" end " + m) }
        }
        Qt.quit()
    }
}
