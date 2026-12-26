import QtQuick
import QtQml.Models
import QtQuick.Templates as T

T.Control {
    id: field
    focusPolicy: Qt.StrongFocus
    property var suggestionModel
    property Component delegate: Item {}
    readonly property DelegateModel delegateModel: DelegateModel {
        model: field.suggestionModel
        delegate: field.delegate
    }
    readonly property int suggestionCount: suggestionModel?.length ?? delegateModel.count
    property int currentIndex: -1
    property int highlightedIndex: -1
    property string text
    property string textRole
    property bool live: true
    property Item searchIndicator
    property Item clearIndicator
    property T.Popup popup
    property string placeholderText
    property bool selectTextByMouse: true
    property int cursorPosition: 0
    readonly property int _lineCursor: contentItem?.cursorPosition ?? cursorPosition
    readonly property int selectionStart: contentItem?.selectionStart ?? 0
    readonly property int selectionEnd: contentItem?.selectionEnd ?? 0
    readonly property string selectedText: contentItem?.selectedText ?? ""
    signal activated(int index)
    signal highlighted(int index)
    signal accepted()
    signal searchTriggered()
    signal textEdited()
    signal searchButtonPressed()
    signal clearButtonPressed()
    function select(first, last) { contentItem?.select?.(first, last) }
    function selectWord() { contentItem?.selectWord?.() }
    function selectAll() { contentItem?.selectAll?.() }
    function deselect() { contentItem?.deselect?.() }
    on_LineCursorChanged: cursorPosition = _lineCursor
    onCursorPositionChanged: if ((contentItem?.cursorPosition ?? cursorPosition) !== cursorPosition) contentItem.cursorPosition = cursorPosition
    onClearButtonPressed: text = ""
}
