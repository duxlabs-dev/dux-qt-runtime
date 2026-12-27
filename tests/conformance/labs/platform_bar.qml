import QtQuick
import Qt.labs.platform as P

Item {
    id: root
    property bool done: false

    component Named: P.Menu { onMenuBarChanged: console.log(title, "in a bar", !!menuBar) }
    P.MenuBar {
        id: bar
        onMenusChanged: console.log("menus", menus.map(m => m.title))
        Named {
            id: file
            title: "file"
            Named { id: recent; title: "recent" }
        }
        QtObject {}
        Named { id: edit; title: "edit" }
    }
    Named { id: help; title: "help" }
    P.SystemTrayIcon {
        id: tray
        tooltip: "tip"
        menu: P.Menu { onSystemTrayIconChanged: console.log("first in tray", !!systemTrayIcon) }
        onVisibleChanged: console.log("visible", visible)
        onMenuChanged: console.log("tray menu", !!menu)
        onIconChanged: console.log("tray icon", icon.name, icon.source, icon.mask)
        onTooltipChanged: console.log("tooltip", tooltip)
        onActivated: why => console.log("activated", why)
        onMessageClicked: console.log("clicked")
    }
    P.Menu { id: second; onSystemTrayIconChanged: console.log("second in tray", !!systemTrayIcon) }

    Component.onCompleted: {
        console.log("-- bar");
        console.log(bar, bar.menus.length, bar.data.length, recent.menuBar, file.menuBar === bar);
        bar.addMenu(help);
        bar.addMenu(help);
        bar.removeMenu(file);
        bar.removeMenu(file);
        bar.insertMenu(0, file);
        bar.clear();
        console.log(bar.menus.length, bar.data.length);
        console.log("-- tray");
        console.log(tray, tray.available, tray.supportsMessages, tray.visible, tray.geometry.width);
        tray.menu = second;
        tray.menu = null;
        tray.icon.name = "x";
        tray.icon.mask = true;
        tray.icon.source = "file:///x.png";
        tray.tooltip = "other";
        tray.activated(P.SystemTrayIcon.Trigger);
        tray.messageClicked();
        console.log(typeof tray.show, typeof tray.hide, typeof tray.showMessage);
        console.log(P.SystemTrayIcon.Unknown, P.SystemTrayIcon.Context, P.SystemTrayIcon.DoubleClick,
                    P.SystemTrayIcon.Trigger, P.SystemTrayIcon.MiddleClick);
        console.log(P.SystemTrayIcon.NoIcon, P.SystemTrayIcon.Information, P.SystemTrayIcon.Warning, P.SystemTrayIcon.Critical);
        done = true;
    }
}
