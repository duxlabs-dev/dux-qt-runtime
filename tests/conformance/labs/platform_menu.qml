import QtQuick
import Qt.labs.platform as P

Item {
    id: root
    property bool done: false

    P.Menu {
        id: top
        title: "menu"
        onItemsChanged: console.log("items", items.map(i => i.text))
        onTitleChanged: console.log("title")
        onEnabledChanged: console.log("enabled")
        onVisibleChanged: console.log("visible")
        onIconChanged: console.log("icon", icon.name, icon.source, icon.mask)
        onFontChanged: console.log("font")
        onMinimumWidthChanged: console.log("minimum")
        onTypeChanged: console.log("type")

        P.MenuItem {
            id: first
            text: "open"
            onMenuChanged: console.log("open in", menu && menu.title)
        }
        P.MenuSeparator { id: line }
        QtObject {}
        P.Menu {
            id: sub
            title: "sub"
            enabled: false
            onParentMenuChanged: console.log("sub in", parentMenu && parentMenu.title)
        }
    }
    P.MenuItem { id: extra; text: "extra"; onMenuChanged: console.log("extra in", menu && menu.title) }
    P.Menu { id: other; title: "other"; onItemsChanged: console.log("other", items.length) }

    Component.onCompleted: {
        console.log("-- made");
        console.log(top, first, line, other.items.length);
        console.log(top.data.length, top.items.length, top.menuBar, top.parentMenu, top.systemTrayIcon);
        console.log(top.minimumWidth, top.type, top.enabled, top.visible, top.icon.mask, first.role, first.shortcut);
        const item = sub.menuItem;
        console.log(top.items[2] === item, item.subMenu === sub, item.menu === top, item.text, item.enabled, first.subMenu);
        item.menuChanged.connect(() => console.log("sub's item in", item.menu && item.menu.title));
        for (const n of ["textChanged", "enabledChanged", "visibleChanged", "iconChanged", "fontChanged"])
            top.menuItem[n].connect(() => console.log("menu's item", n));
        console.log("-- what the item shows");
        top.title = "file";
        top.enabled = false;
        top.visible = false;
        top.icon.name = "pen";
        top.icon.source = "file:///a.png";
        top.icon.mask = true;
        top.font.bold = true;
        top.minimumWidth = 3;
        top.type = P.Menu.EditMenu;
        const own = top.menuItem;
        console.log(own.text, own.enabled, own.visible, own.icon.name, own.icon.source, own.icon.mask);
        console.log("-- insert");
        top.insertItem(0, extra);
        top.insertItem(1, extra);
        top.addItem(extra);
        top.addItem(null);
        top.removeItem(null);
        console.log("-- remove");
        top.removeItem(line);
        top.removeItem(line);
        top.removeMenu(sub);
        console.log(line.menu, sub.parentMenu);
        console.log("-- a menu elsewhere");
        other.addMenu(sub);
        other.insertMenu(0, top);
        console.log(other.items[0].text, top.parentMenu === other);
        console.log("-- clear");
        top.clear();
        console.log(top.items.length, top.data.length);
        try { top.addItem(); } catch (e) { console.log(e); }
        try { top.nothing(); } catch (e) { console.log(e.name); }
        console.log(first, line, extra, sub.title, top.title);
        console.log(typeof top.open, typeof top.close, typeof first?.activate);
        done = true;
    }
}
