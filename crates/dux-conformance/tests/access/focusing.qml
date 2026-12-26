import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 400; height: 300; title: "Focusing"
    component Part: Item { width: 20; height: 10; Accessible.role: Accessible.Pane }
    Part { Accessible.name: "by tab"; activeFocusOnTab: true }
    Part { Accessible.name: "policy"; focusPolicy: Qt.StrongFocus }
    Part { Accessible.name: "click"; focusPolicy: Qt.ClickFocus }
    Part { Accessible.name: "said"; Accessible.focusable: true }
    Part { Accessible.name: "said, off"; Accessible.focusable: true; enabled: false }
    Part { Accessible.name: "not"; Accessible.role: Accessible.Button; Accessible.focusable: false }
    Part { Accessible.name: "not before"; Accessible.focusable: false; Accessible.role: Accessible.Button }
    Part { Accessible.name: "writable"; Accessible.role: Accessible.StaticText; Accessible.readOnly: false }
    Button { text: "no focus"; focusPolicy: Qt.NoFocus; width: 20; height: 10 }
    Button { text: "tab focus"; focusPolicy: Qt.TabFocus; width: 20; height: 10 }
    ItemDelegate { text: "delegate"; focusPolicy: Qt.StrongFocus; width: 20; height: 10 }
    ItemDelegate { text: "marked"; highlighted: true; width: 20; height: 10 }
    FocusScope { id: scope; width: 20; height: 10; Accessible.name: "scope"; Accessible.role: Accessible.Pane
        Item { width: 20; height: 10; Part { id: inner; Accessible.name: "inner"; Accessible.role: Accessible.Button; focus: true } } }
    FocusScope { id: bare; width: 20; height: 10; Accessible.name: "outside"; Item { id: unseen; focus: true } }
}
//! e inner.forceActiveFocus()
//! e unseen.forceActiveFocus()
//! focus by tab
//! focus said
