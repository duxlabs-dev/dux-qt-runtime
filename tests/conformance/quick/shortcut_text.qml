import QtQuick

Item {
    id: root
    Shortcut { id: s }
    Shortcut { id: m; sequences: ["Ctrl+Q", "f1"] }
    Component.onCompleted: {
        console.log(s.sequence, s.sequences, s.enabled, s.autoRepeat, s.context, Qt.ApplicationShortcut, Qt.WindowShortcut)
        for (const t of ["ctrl+shift+s", "Ctrl++", "Ctrl+,", "F12", "esc", "Escape", "Return", "Enter", "Del", "Delete", "Ins", "PgUp", "PgDown", "Page Up", "Space", "Backspace", "Tab", "Shift+Tab", "Backtab", "Meta+Left", "Alt+Return", "Ctrl+K, Ctrl+C", "Ctrl+K,Ctrl+C, A", "Num+5", "a", "Ctrl+Bogus", "Shift+Ctrl+Alt+Meta+Z", "Menu", "Volume Up", "Media Play", "Ctrl+Plus", "=", "Ctrl+=", "", "Home", "?", "Print", "CapsLock", "Back", "Ctrl+\\", "Shift+/"]) {
            s.sequence = t
            console.log(t, "|", s.portableText, "|", s.nativeText, "|", s.sequence)
        }
        s.sequence = Qt.Key_F2 | Qt.ControlModifier
        console.log(s.portableText, s.sequence)
        console.log(m.portableText, m.nativeText, m.sequences)
        Qt.quit()
    }
}
