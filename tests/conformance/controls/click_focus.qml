import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 200; height: 200
    property var input: ["call run"]
    onActiveFocusItemChanged: if (activeFocusItem && activeFocusItem.name) console.log("focus", activeFocusItem.name)
    function press(b) { base.forceActiveFocus(); b.click(); console.log(b.name, b.activeFocus, b.visualFocus, b.focusReason === Qt.OtherFocusReason, b.focusReason === Qt.MouseFocusReason) }
    function run() {
        [button, tab, click, wheel, none, off, item, plain, box].forEach(press)
        base.forceActiveFocus(); box.toggle(); console.log("toggled", box.activeFocus)
        base.forceActiveFocus(); button.animateClick(); console.log("animated", button.activeFocus)
        base.forceActiveFocus(); action.trigger(); console.log("triggered", acts.activeFocus)
    }
    Item { id: base }
    Button { id: button; property string name: "button"; onClicked: console.log("clicked", activeFocus); onPressed: console.log("pressed", activeFocus) }
    Button { id: tab; property string name: "tab"; focusPolicy: Qt.TabFocus }
    Button { id: click; property string name: "click"; focusPolicy: Qt.ClickFocus }
    Button { id: wheel; property string name: "wheel"; focusPolicy: Qt.WheelFocus }
    Button { id: none; property string name: "none"; focusPolicy: Qt.NoFocus }
    Button { id: off; property string name: "off"; enabled: false }
    MenuItem { id: item; property string name: "item" }
    AbstractButton { id: plain; property string name: "plain" }
    CheckBox { id: box; property string name: "box" }
    Action { id: action }
    Button { id: acts; property string name: "acts"; action: action }
}
