// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property var document: null
    property var palette: []
    property color spellColor
    property color matchColor
    signal contentsChanged(var position, var removed, var added)
    function setLine(line, spans, spell, matches) { return false }
    function clear() {}
    function text(start, end) { return "" }
    function replace(start, end, text) {}
    function undoSteps() { return 0 }
}
