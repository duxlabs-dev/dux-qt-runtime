pragma ComponentBehavior: Bound

import QtQuick
import Companion
import qs.Common
import qs.Modules.Notifications
import qs.Modules.Plugins
import qs.Services

BasePill {
    id: button

    property var widgetData: null
    property bool hasUnread: false
    property bool isActive: false
    property bool editingBar: false
    readonly property bool hideWhenEmpty: SettingsData.widgetOption("notificationButton", widgetData, "hideWhenEmpty")
    readonly property bool shouldHide: hideWhenEmpty && !editingBar && widgetData?.enabled !== false
        && NotificationService.notifications.length === 0

    visible: !shouldHide
    width: shouldHide ? 0 : isVerticalOrientation ? barThickness : visualWidth
    height: shouldHide ? 0 : isVerticalOrientation ? visualHeight : barThickness
    acceptMiddleClick: true
    onMiddleClicked: (x, y) => {
        triggerRipple(button, x, y);
        SessionData.setDoNotDisturb(!SessionData.doNotDisturb);
    }

    content: Component {
        Item {
            implicitWidth: bell.iconSize
            implicitHeight: button.contentThickness

            Bell {
                id: bell
                anchors.centerIn: parent
                width: iconSize
                height: iconSize
                iconSize: Math.round(Theme.barIconSize(button.barThickness, -Theme.spacingXS,
                    button.barConfig?.maximizeWidgetIcons, button.barConfig?.iconScale))
                theme: Theme
                foreground: Theme.widgetIconColor
                highlight: Theme.widgetActiveIconColor
                badge: Theme.error
                diameter: NotificationMetrics.unreadDotSize
                muted: SessionData.doNotDisturb
                active: button.isActive
                unread: button.hasUnread
            }
        }
    }
}
