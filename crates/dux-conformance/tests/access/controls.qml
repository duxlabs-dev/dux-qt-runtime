import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 600; height: 900; title: "Controls"
    Button { id: button; text: "&Save && go"; width: 80; height: 20; onClicked: console.log("clicked"); onPressed: console.log("pressed"); onReleased: console.log("released") }
    Button { text: "Checkable"; checkable: true; checked: true; width: 80; height: 20; onToggled: console.log("toggled", checked); onClicked: console.log("clicked", checked) }
    Button { text: "Down"; down: true; width: 80; height: 20 }
    Button { text: "Flat"; flat: true; highlighted: true; enabled: false; width: 80; height: 20 }
    Button { text: "Shown"; Accessible.name: "Other"; Accessible.description: "about"; width: 80; height: 20 }
    Button { text: "Ignored"; Accessible.ignored: true; width: 80; height: 20 }
    Button { text: "Linked"; Accessible.role: Accessible.Link; width: 80; height: 20 }
    Button { id: renamed; text: "Before"; width: 80; height: 20 }
    Button { action: Action { text: "Act&ion"; checkable: true } width: 80; height: 20 }
    RoundButton { text: "Round"; width: 80; height: 20 }
    ToolButton { text: "Tool"; width: 80; height: 20 }
    DelayButton { text: "Delay"; width: 80; height: 20 }
    CheckBox { id: check; text: "Check"; tristate: true; checkState: Qt.PartiallyChecked; width: 80; height: 20; onClicked: console.log("clicked", checkState) }
    RadioButton { text: "Radio"; width: 80; height: 20; onToggled: console.log("toggled", checked) }
    Switch { text: "Switch"; checked: true; width: 80; height: 20; onToggled: console.log("toggled", checked) }
    ItemDelegate { text: "Item"; width: 80; height: 20 }
    CheckDelegate { text: "Check item"; width: 80; height: 20 }
    RadioDelegate { text: "Radio item"; width: 80; height: 20 }
    SwitchDelegate { text: "Switch item"; width: 80; height: 20 }
    SwipeDelegate { text: "Swipe item"; width: 80; height: 20 }
    Slider { id: slider; from: 0; to: 10; value: 3; stepSize: 2; width: 80; height: 20; onMoved: console.log("moved", value); onValueChanged: console.log("value", value) }
    Slider { value: 0.5; Accessible.name: "smooth"; width: 80; height: 20; onValueChanged: console.log("value", value) }
    RangeSlider { from: 0; to: 10; first.value: 2; second.value: 7; width: 80; height: 20 }
    Dial { value: 0.5; width: 80; height: 80 }
    SpinBox { id: spin; from: 0; to: 10; value: 3; stepSize: 2; width: 140; height: 40; onValueModified: console.log("modified", value); onValueChanged: console.log("value", value) }
    SpinBox { Accessible.name: "editable"; editable: true; width: 140; height: 40 }
    ComboBox { id: combo; model: ["one", "two"]; width: 140; height: 40; onActivated: i => console.log("activated", i) }
    ComboBox { Accessible.name: "own"; editable: true; model: ["one", "two"]; width: 140; height: 40 }
    TextField { placeholderText: "hint"; text: "field"; width: 140; height: 40 }
    TextField { placeholderText: "only hint"; width: 140; height: 40 }
    TextField { Accessible.name: "named field"; Accessible.description: "own words"; placeholderText: "hint"; width: 140; height: 40 }
    TextArea { placeholderText: "area hint"; text: "area"; width: 140; height: 40 }
    Label { id: label; text: "Label"; width: 80; height: 20 }
    Label { text: "<b>Rich</b> &amp; label"; width: 80; height: 20 }
    Label { text: "&Buddy"; Accessible.name: "Named"; width: 80; height: 20 }
    ProgressBar { value: 0.4; width: 80; height: 10 }
    ProgressBar { indeterminate: true; Accessible.name: "busy bar"; width: 80; height: 10 }
    BusyIndicator { running: true; width: 40; height: 40 }
    PageIndicator { count: 3; currentIndex: 1; width: 40; height: 10 }
    ScrollBar { size: 0.2; position: 0.4; width: 10; height: 80; orientation: Qt.Vertical }
    ScrollIndicator { size: 0.2; position: 0.4; width: 10; height: 80; orientation: Qt.Vertical }
    Tumbler { model: 3; width: 40; height: 80 }
}
//! press Save & go
//! press Checkable
//! press Before
//! e renamed.text = "&After"
//! press After
//! toggle Check
//! press Check
//! press Radio
//! toggle Switch
//! increase Slider
//! decrease Slider
//! value Slider 9
//! increase smooth
//! increase SpinBox
//! decrease SpinBox
//! value SpinBox 8
//! e combo.currentIndex = 1
//! press Label
//! focus Save & go
//! e label.text = "Changed"
