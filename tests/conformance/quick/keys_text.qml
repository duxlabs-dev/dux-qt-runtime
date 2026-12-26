import QtQuick

Window {
    visible: true; width: 120; height: 80
    property var input: ["key Space", "key Enter keypad", "key Delete", "key Backspace", "key F5", "key Tab", "key Menu", "key Asterisk", "key NumberSign", "key PageUp", "key Z ctrl"]
    Item {
        focus: true
        Keys.onPressed: e => { console.log(e.key, JSON.stringify(e.text), e.modifiers, e.nativeScanCode, e.matches(StandardKey.Undo), e.matches(StandardKey.Refresh)); e.accepted = true }
        Keys.onSpacePressed: e => { console.log("space"); e.accepted = false }
        Keys.onEnterPressed: e => { console.log("enter"); e.accepted = false }
        Keys.onDeletePressed: e => { console.log("delete"); e.accepted = false }
        Keys.onTabPressed: e => { console.log("tab"); e.accepted = false }
        Keys.onMenuPressed: e => { console.log("menu"); e.accepted = false }
        Keys.onAsteriskPressed: e => { console.log("asterisk"); e.accepted = false }
        Keys.onNumberSignPressed: e => { console.log("number"); e.accepted = false }
    }
}
