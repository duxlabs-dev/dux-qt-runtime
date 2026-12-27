import QtQuick
import Qt.labs.platform as P

Item {
    id: root
    property bool done: false

    P.MenuItem {
        id: item
        text: "a"
        onCheckableChanged: console.log("checkable", checkable)
        onCheckedChanged: console.log("checked", checked)
        onEnabledChanged: console.log("enabled", enabled)
        onVisibleChanged: console.log("visible", visible)
        onSeparatorChanged: console.log("separator", separator)
        onIconChanged: console.log("icon", icon.name, icon.source, icon.mask)
        onShortcutChanged: console.log("shortcut", shortcut)
        onRoleChanged: console.log("role", role)
        onTextChanged: console.log("text", text)
        onFontChanged: console.log("font")
        onTriggered: console.log("triggered")
        onHovered: console.log("hovered")
    }
    P.MenuSeparator { id: line; onSeparatorChanged: console.log("line", separator) }
    P.MenuItem { id: written; checked: true; icon.name: "x"; onCheckableChanged: console.log("written checkable") }

    Component.onCompleted: {
        console.log("--");
        console.log(written.checkable, written.checked);
        item.toggle();
        item.checked = true;
        item.checkable = false;
        console.log(item.checked);
        item.checked = false;
        item.checked = true;
        item.toggle();
        item.toggle();
        item.icon.name = "x";
        item.icon.name = "x";
        item.icon.source = "file:///x.png";
        item.icon.mask = true;
        item.shortcut = "Ctrl+C";
        item.shortcut = StandardKey.Copy;
        item.shortcut = undefined;
        item.role = P.MenuItem.QuitRole;
        item.role = 40;
        item.text = "b";
        item.font.bold = true;
        item.enabled = false;
        item.visible = false;
        item.separator = true;
        item.triggered();
        item.hovered();
        console.log(line.separator, line.text === "", line.enabled);
        line.separator = false;
        console.log(P.MenuItem.NoRole, P.MenuItem.TextHeuristicRole, P.MenuItem.ApplicationSpecificRole,
                    P.MenuItem.AboutQtRole, P.MenuItem.AboutRole, P.MenuItem.PreferencesRole, P.MenuItem.QuitRole,
                    P.MenuItem.CutRole, P.MenuItem.CopyRole, P.MenuItem.PasteRole, P.MenuItem.SelectAllRole, P.MenuItem.RoleCount);
        console.log(P.Menu.DefaultMenu, P.Menu.EditMenu);
        console.log(typeof item.activate, typeof item.trigger, typeof item.toggle);
        done = true;
    }
}
