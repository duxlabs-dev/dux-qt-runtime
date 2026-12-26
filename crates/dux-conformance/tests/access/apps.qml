import QtQuick
import QtQuick.Controls
Window {
    id: win
    visible: true; width: 600; height: 900; title: "Apps"
    // DWindowHandle, StyledButton
    Rectangle { id: styled; activeFocusOnTab: true; focus: true; width: 80; height: 20
        Accessible.role: Accessible.Button; Accessible.name: "Close"; Accessible.onPressAction: console.log("pressed close")
        Text { text: "close"; Accessible.ignored: true } }
    // no action handler: only a MouseArea
    Rectangle { y: 20; width: 80; height: 20; Accessible.role: Accessible.Button; Accessible.name: "Mouse"; MouseArea { anchors.fill: parent; onClicked: console.log("mouse clicked") } }
    // DToggle, SettingsToggleRow
    Rectangle { id: toggle; y: 40; width: 80; height: 20; property bool checked: false; activeFocusOnTab: true
        Accessible.role: Accessible.CheckBox; Accessible.name: "Toggle"; Accessible.description: "A row"; Accessible.checkable: true; Accessible.checked: checked; Accessible.onToggleAction: checked = !checked }
    CheckBox { id: box; y: 60; width: 80; height: 20; text: "Box"; onToggled: console.log("box", checked) }
    // rows of radio buttons
    Repeater { id: radios; model: ["Day", "Week"]; property int current: 0
        Rectangle { required property int index; required property string modelData; x: 80 * index; y: 80; width: 80; height: 20
            Accessible.role: Accessible.RadioButton; Accessible.name: modelData; Accessible.checkable: true; Accessible.checked: radios.current === index; Accessible.onPressAction: radios.current = index } }
    // DSlider
    Rectangle { id: slide; y: 100; width: 80; height: 20; property int value: 5; property int minimumValue: 0; property int maximumValue: 10; property int stepSize: 1; activeFocusOnTab: true
        Accessible.role: Accessible.Slider; Accessible.name: "Volume"; Accessible.onIncreaseAction: value++; Accessible.onDecreaseAction: value-- }
    Slider { y: 120; width: 80; height: 20; from: 0; to: 1; stepSize: 0.25; Accessible.name: "Plain"; onMoved: console.log("moved", value) }
    // DDropdown
    Rectangle { id: drop; y: 140; width: 80; height: 20; Accessible.role: Accessible.ComboBox; Accessible.name: "Drop"; Accessible.expandable: true; Accessible.expanded: menu.visible; Accessible.onPressAction: menu.open() }
    Popup { id: menu; x: 100; y: 140; width: 100; height: 60; padding: 0; focus: true
        contentItem: ListView { model: ["One", "Two"]; delegate: Rectangle { required property string modelData; required property int index; width: 100; height: 20; Accessible.role: Accessible.ListItem; Accessible.name: modelData; Accessible.selected: index === 1; Accessible.onPressAction: menu.close() } } }
    // tabs
    Row { y: 210; Accessible.role: Accessible.PageTabList; Repeater { model: 2; Rectangle { required property int index; width: 40; height: 20; Accessible.role: Accessible.PageTab; Accessible.name: "Tab " + index; Accessible.selected: index === 0; Accessible.onPressAction: console.log("tab", index) } } }
    Item { y: 230; width: 80; height: 20; Accessible.name: "Nameless role" }
    Item { y: 250; width: 80; height: 20; Accessible.role: Accessible.Grouping; Accessible.name: "Group"; Text { text: "in group" } StyledText { text: "said" } }
    component StyledText: Text { width: 40; height: 17; Accessible.role: Accessible.StaticText; Accessible.name: text }
    Text { y: 270; text: "plain text" }
    Rectangle { y: 290; width: 80; height: 10; Accessible.role: Accessible.ProgressBar; Accessible.name: "Progress"; property real value: 0.3 }
    Item { y: 300; width: 80; height: 10; Accessible.role: Accessible.Graphic; Accessible.name: "Picture" }
    Item { y: 310; width: 80; height: 10; Accessible.role: Accessible.Chart; Accessible.name: "Chart" }
    Item { y: 320; width: 80; height: 10; Accessible.role: Accessible.Link; Accessible.name: "Link"; Accessible.onPressAction: console.log("link") }
    Item { y: 330; width: 80; height: 10; Accessible.role: Accessible.Separator }
    Item { y: 340; width: 80; height: 10; Accessible.role: Accessible.Grip; Accessible.name: "Grip"; Accessible.onIncreaseAction: console.log("inc"); Accessible.onDecreaseAction: console.log("dec") }
    TextInput { id: input; y: 350; width: 80; height: 20; text: "typed"; Accessible.name: "Input" }
    TextInput { y: 370; width: 80; height: 20; text: "secret"; echoMode: TextInput.Password; Accessible.name: "Password"; Accessible.passwordEdit: true }
    TextEdit { id: edit; y: 390; width: 80; height: 40; text: "two\nlines"; Accessible.name: "Edit" }
    TextField { y: 430; width: 80; height: 30; placeholderText: "Search"; Accessible.name: "Search"; Accessible.searchEdit: true }
    SpinBox { y: 460; width: 140; height: 40; editable: true; value: 4; Accessible.name: "Spin" }
    ListView { y: 500; width: 100; height: 40; model: 5; clip: true; Accessible.role: Accessible.List; Accessible.name: "List"; delegate: Item { required property int index; width: 100; height: 20; Accessible.role: Accessible.ListItem; Accessible.name: "Row " + index; Accessible.selectable: true; Accessible.selected: index === 1; Accessible.onPressAction: console.log("row", index) } }
    Item { y: 540; Accessible.role: Accessible.Dialog; Accessible.name: "Panel"; width: 100; height: 20; Button { text: "Within"; width: 60; height: 20; onClicked: console.log("within") } }
    Item { y: 560; enabled: false; width: 80; height: 20; Accessible.role: Accessible.Button; Accessible.name: "Off"; Accessible.onPressAction: console.log("off") }
    Item { y: 580; visible: false; width: 80; height: 20; Accessible.role: Accessible.Button; Accessible.name: "Hidden" }
    Dialog { id: dialog; font.family: "Google Sans Flex"; font.pixelSize: 13; x: 200; y: 300; width: 200; height: 120; modal: true; title: "Sure?"; standardButtons: Dialog.Ok | Dialog.Cancel; onAccepted: console.log("accepted") }
    Button { y: 600; width: 80; height: 20; text: "Ask"; onClicked: dialog.open() }
    Item { y: 620; width: 80; height: 20; Accessible.role: Accessible.StaticText; Accessible.name: win.busy ? "Busy" : "Idle" }
    property bool busy: false
    Button { y: 640; width: 80; height: 20; text: "Work"; onClicked: win.busy = !win.busy }
}
//! press Close
//! press Mouse
//! press Toggle
//! press Box
//! press Week
//! increase Volume
//! decrease Volume
//! value Volume 8
//! increase Plain
//! value Plain 0.5
//! focus Volume
//! focus Input
//! text Input changed
//! focus Edit
//! press Drop
//! press One
//! press Tab 1
//! press Link
//! increase Grip
//! press Row 2
//! press Within
//! press Off
//! press Work
//! press Ask
//! press OK
