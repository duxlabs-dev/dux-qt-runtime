// Written by make_stubs.py.
pragma Singleton
import QtQuick
import "../../"

QtObject {
    id: root
    property var nodes: ({ values: [] })
    property var links: ({ values: [] })
    property var linkGroups: ({ values: [] })
    property var defaultAudioSink: null
    property var defaultAudioSource: null
    property var preferredDefaultAudioSink: null
    property var preferredDefaultAudioSource: null
    property bool ready
    signal defaultConfiguredAudioSinkChanged()
    signal defaultConfiguredAudioSourceChanged()
}
