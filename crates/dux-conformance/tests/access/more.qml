import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 600; height: 500; title: "More"
    SearchField { width: 140; height: 40; text: "find" }
    DoubleSpinBox { width: 140; height: 40; value: 1.5 }
    ItemDelegate { text: "&Pressed"; width: 80; height: 20; onClicked: console.log("item clicked") }
    SwitchDelegate { text: "Toggled"; width: 80; height: 20; onToggled: console.log("toggled", checked) }
    Button { text: "unfocused"; focusPolicy: Qt.NoFocus; width: 80; height: 20; onClicked: console.log("clicked") }
    Button { text: "off"; enabled: false; width: 80; height: 20; onClicked: console.log("clicked off") }
    CheckBox { text: "off box"; enabled: false; width: 80; height: 20; onToggled: console.log("toggled off") }
    Slider { Accessible.name: "off slider"; enabled: false; stepSize: 1; to: 5; width: 80; height: 20; onValueChanged: console.log("value", value) }
    ScrollBar { Accessible.name: "bar"; size: 0.2; position: 0.4; stepSize: 0.1; width: 10; height: 80; onPositionChanged: console.log("position", position.toFixed(3)) }
    Dial { Accessible.name: "dial"; to: 10; stepSize: 1; width: 40; height: 40; onValueChanged: console.log("dial", value) }
    Label { text: "head"; Accessible.role: Accessible.Heading; width: 80; height: 20 }
    Button { text: "quiet"; Accessible.name: ""; width: 80; height: 20 }
    CheckBox { text: "said"; checked: true; Accessible.checked: false; width: 80; height: 20 }
    RangeSlider { Accessible.name: "range"; stepSize: 1; to: 5; width: 80; height: 20 }
}
//! press Pressed
//! press Toggled
//! press unfocused
//! press off
//! press off box
//! increase bar
//! decrease bar
//! value bar 100
//! value bar 0
//! value dial 4
//! focus said
