import QtQuick
import Qt.labs.platform as P

Item {
    id: root
    property bool done: false

    component Item1: P.MenuItem {
        onCheckedChanged: console.log(text, "checked", checked)
        onGroupChanged: console.log(text, "group", !!group)
        onEnabledChanged: console.log(text, "enabled", enabled)
        onVisibleChanged: console.log(text, "visible", visible)
    }
    Item1 { id: a; text: "a" }
    Item1 { id: b; text: "b"; checkable: true; checked: true }
    Item1 { id: c; text: "c"; checkable: true; checked: true }
    Item1 { id: d; text: "d"; enabled: false }

    P.MenuItemGroup {
        id: group
        onItemsChanged: console.log("items", items.length)
        onCheckedItemChanged: console.log("checkedItem", checkedItem && checkedItem.text)
        onEnabledChanged: console.log("group enabled", enabled)
        onVisibleChanged: console.log("group visible", visible)
        onExclusiveChanged: console.log("exclusive", exclusive)
        onTriggered: item => console.log("triggered", item.text)
        onHovered: item => console.log("hovered", item.text)
    }
    P.MenuItemGroup { id: off; enabled: false; visible: false }
    P.MenuItemGroup { id: written; items: [w1, w2] }
    Item1 { id: w1; text: "w1" }
    Item1 { id: w2; text: "w2"; checkable: true; checked: true }

    Component.onCompleted: {
        console.log("-- made");
        console.log(group, written.items.length, written.checkedItem === w2, w1.group === written);
        console.log("-- add");
        group.addItem(b);
        group.addItem(b);
        group.addItem(c);
        a.group = group;
        console.log("-- check");
        a.checked = true;
        b.toggle();
        b.checked = false;
        console.log(group.checkedItem.text);
        group.checkedItem = c;
        group.checkedItem = null;
        console.log("-- not exclusive");
        group.exclusive = false;
        a.checked = true;
        b.checked = true;
        console.log(group.checkedItem);
        group.checkedItem = a;
        group.checkedItem = b;
        group.exclusive = true;
        a.checked = true;
        console.log("-- together");
        group.addItem(d);
        group.enabled = false;
        a.enabled = false;
        a.enabled = true;
        group.enabled = true;
        group.visible = false;
        group.visible = true;
        a.triggered();
        b.hovered();
        console.log("-- leave");
        group.removeItem(c);
        group.removeItem(c);
        group.removeItem(a);
        group.clear();
        console.log(b.group, d.group);
        console.log("-- into one that is off");
        off.addItem(b);
        b.enabled = false;
        b.enabled = true;
        off.enabled = true;
        off.removeItem(b);
        done = true;
    }
}
