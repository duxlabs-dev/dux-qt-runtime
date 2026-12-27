//@ pragma UseQApplication
//@ pragma RenderControl
import QtQuick
import Quickshell
import Quickshell.Io
import qs.Services

ShellRoot {
    Loader { source: "shell.qml" }
    IpcHandler {
        target: "inspection"
        function check(reply: bool): string {
            for (const wrapper of NotificationService.visibleNotifications) {
                const n = wrapper.notification
                if (!n) continue
                const info = [n.summary, n.hasInlineReply, n.actions.length, !!n.image, wrapper.popup]
                if (reply && n.hasInlineReply) n.sendInlineReply("Fixture reply")
                return "NOTICE " + info.join(" ")
            }
            return "NO_NOTICE " + NotificationService.notifications.length
        }
    }
}
