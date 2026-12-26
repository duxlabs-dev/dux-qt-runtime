import QtQuick

Window {
    visible: true; width: 400; height: 300; title: "Main"
    component Part: Item { width: 20; height: 10; Accessible.id: "part" }

    Part { Accessible.role: Accessible.CheckBox; Accessible.name: "set"; Accessible.checkable: true; Accessible.checked: true }
    Part { id: box; Accessible.role: Accessible.CheckBox; Accessible.name: "own"; property bool checked: true }
    Part { Accessible.role: Accessible.RadioButton; Accessible.name: "radio"; property bool checked: true }
    Part { Accessible.role: Accessible.Switch; Accessible.name: "switch"; property bool checked: true }
    Part { Accessible.role: Accessible.Button; Accessible.name: "button"; property bool checked: true; property bool checkable: true }
    Part { Accessible.role: Accessible.Button; Accessible.name: "toggle"; Accessible.checkable: true }
    Part { Accessible.role: Accessible.MenuItem; Accessible.name: "menu item"; property bool checked: true; property bool checkable: true }
    Part { Accessible.role: Accessible.ListItem; Accessible.name: "row"; Accessible.selectable: true; Accessible.selected: true }
    Part { Accessible.role: Accessible.PageTab; Accessible.name: "tab"; property bool checked: true }
    Part { Accessible.role: Accessible.Link; Accessible.name: "link" }
    Part { Accessible.role: Accessible.List; Accessible.name: "list" }
    Part { Accessible.role: Accessible.Dialog; Accessible.name: "dialog" }
    Part { Accessible.role: Accessible.StaticText; Accessible.name: "text" }
    Part { Accessible.role: Accessible.StaticText; property string text: "own text" }
    Part { Accessible.role: Accessible.EditableText; Accessible.name: "field"; property string text: "typed" }
    Part { Accessible.role: Accessible.EditableText; Accessible.name: "fixed"; Accessible.readOnly: true }
    Part { Accessible.role: Accessible.Graphic; Accessible.name: "image"; Accessible.focusable: true }
    Part { Accessible.role: Accessible.Heading; Accessible.name: "heading" }
    Part { Accessible.role: Accessible.PopupMenu; Accessible.name: "menu" }
    Part { Accessible.role: Accessible.ToolTip; Accessible.name: "tip" }
    Part { Accessible.role: Accessible.TabFence ?? 0; Accessible.name: "none" }
    Part {
        Accessible.role: Accessible.ComboBox; Accessible.name: "all"
        Accessible.expandable: true; Accessible.expanded: true; Accessible.selected: true; Accessible.selectable: true
        Accessible.pressed: true; Accessible.defaultButton: true; Accessible.multiLine: true; Accessible.searchEdit: true
        Accessible.selectableText: true; Accessible.editable: true; Accessible.focused: true
        Accessible.checkStateMixed: true; Accessible.readOnly: true; Accessible.passwordEdit: true
    }
    Part { Accessible.role: Accessible.ComboBox; Accessible.name: "closed"; Accessible.expandable: true }
    Part { id: slider; Accessible.role: Accessible.Slider; Accessible.name: "slider"; property real value: 3; property real minimumValue: 1; property real maximumValue: 6; property real stepSize: 2 }
    Part { Accessible.role: Accessible.Slider; Accessible.name: "from to"; property real value: 3; property real from: 1; property real to: 6 }
    Part { Accessible.role: Accessible.SpinBox; Accessible.name: "spin"; property int value: 3 }
    Part { Accessible.role: Accessible.ProgressBar; Accessible.name: "progress"; property real value: 0.5 }
    Part { Accessible.role: Accessible.ScrollBar; Accessible.name: "bar"; property real value: 0.5 }
    Part { Accessible.role: Accessible.Dial; Accessible.name: "dial"; property real value: 0.5 }
    Part { Accessible.role: Accessible.Button; Accessible.name: "focus"; focus: true }
    Part { id: tabbed; Accessible.role: Accessible.Button; Accessible.name: "by tab"; activeFocusOnTab: true }
    Part { Accessible.role: Accessible.Button; Accessible.name: "labelled"; Accessible.labelledBy: tabbed }
}
//! e tabbed.forceActiveFocus()
//! e box.checked = false
//! e slider.value = 4
