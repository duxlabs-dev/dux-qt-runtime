//@ pragma Env QT_QUICK_CONTROLS_STYLE=Material
//@ pragma UseQApplication
//@ pragma RenderControl
import QtQuick
import Quickshell
import Quickshell.Io
import qs.Services
import qs.Modules.OSD

ShellRoot {
    id: root
    Loader { source: "shell.qml" }
    readonly property var output: Quickshell.screens[0]
    VolumeOSD { id: audio; modelData: root.output; available: true; maximum: 100; value: 42; iconName: "volume_up" }
    MicVolumeOSD { id: mic; modelData: root.output; available: true; value: 63; maximum: 100; iconName: "mic" }
    MediaVolumeOSD { id: media; modelData: root.output; available: true; value: 21 }
    BrightnessOSD { id: light; modelData: root.output; displayLevel: 70; available: true; maximum: 100 }
    AudioOutputOSD { id: speaker; modelData: root.output; deviceName: "Lake speakers" }
    AirplaneModeOSD { id: flight; modelData: root.output }
    BreakWarningOSD { id: pause; modelData: root.output; remainingSeconds: 40 }
    CapsLockOSD { id: caps; modelData: root.output }
    NumLockOSD { id: num; modelData: root.output }
    DoNotDisturbOSD { id: dnd; modelData: root.output }
    IdleInhibitorOSD { id: idle; modelData: root.output }
    KeyboardLayoutOSD { id: layout; modelData: root.output; label: "US" }
    InputMethodOSD { id: inputMethod; modelData: root.output; label: "Sample" }
    PowerProfileOSD { id: power; modelData: root.output; profileIcon: "eco" }
    TouchpadOSD { id: pad; modelData: root.output }
    WorkspaceOSD { id: workspace; modelData: root.output; workspaceLabel: "Studio" }
    MediaPlaybackOSD {
        id: playing
        modelData: root.output
        content: MediaPlaybackContent {
            vertical: false
            watcher: QtObject {
                property var player: ({canTogglePlaying:true})
                property int artDecodeSize: 64
                property bool playing: true
                property string displayTitle: "River"
                property string displayArtist: "Blue"
                property string displayAlbum: "Summer"
                property string displayIcon: "music_note"
                property string displayArtUrl: ""
                property string displayArt: ""
            }
        }
    }
    IpcHandler {
        target: "samples"
        function pulse(kind: string): string {
            const views = [audio, mic, media, light, speaker, flight, pause, caps, num, dnd, idle, layout, inputMethod, power, pad, workspace, playing]
            const view = views[parseInt(kind)]
            view.show()
            return "PULSE " + kind + " " + view.shouldBeVisible
        }
    }
}
