import QtQuick
import QtQuick.Controls.Material

Rectangle {
    width: 530; height: 236
    Material.theme: Material.Dark
    Material.accent: Material.Teal
    color: Material.background
    Button { x: 10; y: 8; width: 140; text: "Send" }
    Button { x: 170; y: 8; width: 140; text: "Save"; highlighted: true }
    Button { x: 330; y: 8; width: 140; text: "Cancel"; down: true }
    CheckBox { x: 10; y: 70; text: "Include" }
    CheckBox { x: 170; y: 70; text: "Include"; checked: true }
    RadioButton { x: 330; y: 70; text: "Choice" }
    Switch { x: 10; y: 130; text: "Sync" }
    Switch { x: 170; y: 130; text: "Sync"; checked: true }
    Switch { x: 330; y: 130; text: "Sync"; checked: true; enabled: false }
    Slider { x: 10; y: 180; width: 230; value: 0.35 }
    RangeSlider { x: 260; y: 180; width: 230; first.value: 0.25; second.value: 0.75 }
    ScrollBar { x: 500; y: 12; height: 210; position: 0.2; size: 0.45; active: true; policy: ScrollBar.AlwaysOn }
}
