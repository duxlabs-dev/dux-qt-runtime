import QtQuick

// What an effect samples: the input itself where it has a texture, or one made of it.
Item {
    id: root

    property var input
    readonly property bool direct: input instanceof ShaderEffectSource || !!input?.layer?.enabled || (input instanceof Image && input.fillMode === Image.Stretch && !input.mirror)
    readonly property var output: direct ? input : (input ? texture : null)

    visible: false

    ShaderEffectSource {
        id: texture

        sourceItem: root.direct ? null : root.input ?? null
        visible: false
    }
}
