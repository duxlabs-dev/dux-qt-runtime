//@ pragma Env QT_QUICK_CONTROLS_STYLE=Material
//@ pragma UseQApplication
//@ pragma RenderControl
import QtQuick
import Quickshell
import Quickshell.Io
import qs.Services
import "Common/settings/ConfigProfiles.js" as Profiles

ShellRoot {
    Loader { source: "shell.qml" }
    IpcHandler {
        target: "inspection"
        function expand(bottom: bool): string {
            const win = PopoutService.settingsModal
            if (!win || !win.visible) return "NO_SETTINGS"
            const queue = [win.contentItem]
            let visited = 0, sections = 0, changed = 0, extent = 0
            while (queue.length && visited++ < 60000) {
                const item = queue.pop()
                if (!item || !item.visible) continue
                if (typeof item.overflowSettingsExpanded === "boolean" && item.title) {
                    sections++
                    if (!item.overflowSettingsExpanded) {
                        item.overflowSettingsExpanded = true
                        changed++
                    }
                }
                if (item.expandedCategories && item.profile) {
                    sections += Profiles.CATEGORIES.length
                    if (item.expandedCategories.length !== Profiles.CATEGORIES.length) {
                        item.expandedCategories = Profiles.CATEGORIES.map(c => c.id)
                        changed++
                    }
                }
                if (item.collapsible === true && typeof item.expanded === "boolean") {
                    sections++
                    if (!item.expanded) {
                        item.expanded = true
                        changed++
                    }
                }
                if (typeof item.contentY === "number" && item.height > 200 && item.width > win.width * .5) {
                    const end = Math.max(0, item.contentHeight - item.height)
                    extent = Math.max(extent, end)
                    // A ListView header can begin above contentY zero.
                    if (typeof item.positionViewAtBeginning === "function") {
                        if (bottom) item.positionViewAtEnd()
                        else item.positionViewAtBeginning()
                    } else {
                        item.contentY = (item.originY || 0) + (bottom ? end : 0)
                    }
                }
                for (let i = 0; i < item.children.length; i++)
                    queue.push(item.children[i])
            }
            return "EXPANDED " + [sections, changed, visited, extent].join(" ")
        }
    }
}
