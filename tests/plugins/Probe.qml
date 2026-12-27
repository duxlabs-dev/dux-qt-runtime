import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Modules.DDash
import qs.Services

// Added to the copy of the shell: does what its settings and its bar do, by a call.
Scope {
    id: probe
    property string outcome: ""
    property var desktop: null

    function bar(ids) {
        SettingsData.updateBarConfig("default", {
            leftWidgets: ids,
            centerWidgets: [],
            rightWidgets: ["controlCenterButton"]
        });
    }

    IpcHandler {
        target: "probe"

        function enable(id: string): string {
            probe.outcome = "waiting";
            PluginService.enablePlugin(id, ok => probe.outcome = ok ? "ok" : "failed");
            return probe.outcome;
        }
        function reload(id: string): string {
            return PluginService.reloadPlugin(id) ? "ok" : "failed";
        }
        function disable(id: string): string {
            return PluginService.disablePlugin(id) ? "ok" : "failed";
        }
        function state(id: string): string {
            const plugin = PluginService.availablePlugins[id];
            const widget = BarWidgetService.hasWidget(id) ? BarWidgetService.getWidgetOnFocusedScreen(id) : null;
            const of = map => map[id] !== undefined;
            return JSON.stringify({
                known: !!plugin,
                loaded: PluginService.isPluginLoaded(id),
                outcome: probe.outcome,
                error: PluginService.pluginLoadErrors[id] ?? null,
                surfaces: plugin?.surfaces ?? [],
                trigger: PluginService.getPluginTrigger(id),
                held: ["pluginWidgetComponents", "pluginDaemonComponents", "pluginLauncherComponents", "pluginDesktopComponents", "pluginDashComponents", "pluginDashCardComponents", "pluginInstances", "pluginDaemonInstances"].filter(k => of(PluginService[k])),
                globals: Object.keys(PluginService.globalVars[id] ?? {}),
                bar: widget ? [Math.round(widget.width), Math.round(widget.height), widget.effectiveVisible ?? null] : null,
                popout: widget?.popoutTarget ? [widget.popoutTarget.shouldBeVisible] : null,
                saved: SettingsData.getPluginSettingsForPlugin(id)
            });
        }
        function bars(ids: string): void {
            probe.bar(ids ? ids.split(",") : []);
        }
        function popout(id: string): string {
            if (!BarWidgetService.ensureWidget(id))
                return "no widget";
            return BarWidgetService.triggerWidgetPopout(id) ? "ok" : "failed";
        }
        function settings(id: string): void {
            PopoutService.openSettingsWithTab(SettingsTabs.pluginPrefix + id);
        }
        function place(id: string): void {
            probe.desktop = SettingsData.createDesktopWidgetInstance(id, id, {}).id;
        }
        function placed(): void {
            SettingsUiState.selectedDesktopWidgetId = probe.desktop;
            SettingsUiState.selectedWidgetTitle = "Widget";
            PopoutService.openSettingsWithTab("desktop_widget");
        }
        function controls(id: string): void {
            SettingsData.set("controlCenterWidgets", [{
                    id: "plugin_" + id,
                    enabled: true,
                    w: 4,
                    h: 2
                }]);
        }
        function card(id: string): void {
            SettingsData.set("dashCards", [{
                    id: "plugin_" + id,
                    w: 3,
                    h: 3,
                    col: 0,
                    row: 0
                }]);
        }
        function clear(): void {
            if (probe.desktop)
                SettingsData.removeDesktopWidgetInstance(probe.desktop);
            probe.desktop = null;
            SettingsData.set("controlCenterWidgets", []);
            SettingsData.set("dashCards", []);
            PopoutService.closeSettings();
            PopoutService.closeDankLauncherV2();
            PopoutManager.closeAllPopouts();
        }
        // What keeps documents from loading, of those that have a mistake.
        function files(urls: string): string {
            const wrong = {};
            for (const url of urls.split("\n")) {
                const component = Qt.createComponent(url, Component.PreferSynchronous);
                if (component.status === Component.Error)
                    wrong[url] = component.errorString();
                component.destroy();
            }
            return JSON.stringify(wrong);
        }
        function collect(): void {
            gc();
        }
        function toasts(): void {
            ToastService.hideToast();
        }
    }
}
