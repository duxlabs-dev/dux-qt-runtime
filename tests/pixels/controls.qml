import QtQuick
import QtQuick.Controls

Rectangle {
    width: 660; height: 408; color: "#f7f7f7"
    Button { x: 10; y: 8; width:140; text:"Send" }
    Button { x: 170; y: 8; width:140; text:"Save"; highlighted:true }
    Button { x: 330; y: 8; width:140; text:"Cancel"; down:true }
    Button { x: 490; y: 8; width:140; text:"Disabled"; enabled:false }
    CheckBox { x: 10; y: 70; text:"Include" }
    CheckBox { x: 170; y: 70; text:"Include"; checked:true }
    RadioButton { x: 330; y: 70; text:"Choice" }
    RadioButton { x: 490; y: 70; text:"Choice";checked:true }
    Switch { x:10; y:130; text:"Sync" }
    Switch { x:170; y:130; text:"Sync"; checked:true }
    ToolButton { x:330; y:130; text:"Edit" }
    RoundButton { x:490; y:130; text:"+" }
    Slider {x:10; y:190; width:230; value:0.35}
    RangeSlider {x:260; y:190; width:230; first.value:0.25; second.value:0.75}
    ScrollBar {x:620;y:190;height:180;position:0.2;size:0.45;active:true;policy:ScrollBar.AlwaysOn}
    ProgressBar {x:10; y:254; width:230; value:0.55}
    ComboBox {x:260; y:254; width:150;model:["Today","Tomorrow"]}
    SpinBox {x:430;y:254;width:170;value:42}
    TabButton {x:10; y:330; width:100; text:"Active"; checked:true}
    TabButton {x:110; y:330; width:100; text:"Other"}
    ItemDelegate {x:260; y:330; width:150; text:"Menu item"}
    Label {x:430; y:330; text:"Calendar"}
}
