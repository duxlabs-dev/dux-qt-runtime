import QtQuick

Item {
    Shortcut { id: s }
    Component.onCompleted: {
        for (const n of ["HelpContents", "WhatsThis", "Open", "Close", "Save", "New", "Delete", "Cut", "Copy", "Paste", "Undo", "Redo", "Back", "Forward", "Refresh", "ZoomIn", "ZoomOut", "Print", "AddTab", "NextChild", "PreviousChild", "Find", "FindNext", "FindPrevious", "Replace", "SelectAll", "Bold", "Italic", "Underline", "MoveToNextChar", "MoveToPreviousChar", "MoveToNextWord", "MoveToPreviousWord", "MoveToNextLine", "MoveToPreviousLine", "MoveToNextPage", "MoveToPreviousPage", "MoveToStartOfLine", "MoveToEndOfLine", "MoveToStartOfBlock", "MoveToEndOfBlock", "MoveToStartOfDocument", "MoveToEndOfDocument", "SelectNextChar", "SelectPreviousChar", "SelectNextWord", "SelectPreviousWord", "SelectNextLine", "SelectPreviousLine", "SelectNextPage", "SelectPreviousPage", "SelectStartOfLine", "SelectEndOfLine", "SelectStartOfBlock", "SelectEndOfBlock", "SelectStartOfDocument", "SelectEndOfDocument", "DeleteStartOfWord", "DeleteEndOfWord", "DeleteEndOfLine", "InsertParagraphSeparator", "InsertLineSeparator", "SaveAs", "Preferences", "Quit", "FullScreen", "Deselect", "DeleteCompleteLine", "Backspace", "Cancel"]) {
            s.sequences = [StandardKey[n]]
            console.log(n, StandardKey[n], "|", s.portableText)
        }
        Qt.quit()
    }
}
