import QtQuick
import QtQuick.Shapes

// Change signals not named after their property.
Item {
    id: root
    property bool done: false

    Image {
        id: image
        width: 50
        height: 50
        onPaintedGeometryChanged: console.log("painted", paintedWidth, paintedHeight)
    }
    Scale {
        id: stretch
        onScaleChanged: console.log("scale", xScale, yScale, zScale)
        onXScaleChanged: console.log("x")
        onOriginChanged: console.log("origin")
    }
    SpringAnimation {
        id: spring
        onSyncChanged: console.log("sync")
        onLoopCountChanged: console.log("loops", loops)
    }
    XAnimator { id: animator; onTargetItemChanged: console.log("target", target === root) }
    Grid {
        id: grid
        onHorizontalAlignmentChanged: console.log("across", horizontalItemAlignment)
        onEffectiveHorizontalAlignmentChanged: console.log("across in effect", effectiveHorizontalItemAlignment)
        onVerticalAlignmentChanged: console.log("down", verticalItemAlignment)
    }
    TextInput {
        validator: IntValidator { id: whole; onLocaleNameChanged: console.log("locale", locale) }
    }
    TextInput {
        validator: DoubleValidator { id: real; onLocaleNameChanged: console.log("locale", locale) }
    }
    SystemPalette { id: colors; onPaletteChanged: console.log("palette", colorGroup) }
    Binding { id: binding; property: "z"; value: 1; onObjectChanged: console.log("object") }
    Shape {
        ShapePath {
            id: line
            onShapePathChanged: console.log("shape path")
            onStrokeWidthChanged: console.log("stroke")
            onChanged: console.log("path")
        }
    }
    GridMesh { id: mesh; onGeometryChanged: console.log("mesh"); onResolutionChanged: console.log("resolution") }
    BorderImage { id: frame; border.onLeftBorderChanged: console.log("left"); border.onTopBorderChanged: console.log("top") }
    Item { id: layered; layer.onNameChanged: console.log("layer name"); layer.onSizeChanged: console.log("layer size") }
    ListView {
        id: list
        onAddTransitionChanged: console.log("add", add !== null)
        onAddDisplacedTransitionChanged: console.log("add displaced")
        onDisplacedTransitionChanged: console.log("displaced")
        onMoveTransitionChanged: console.log("move")
        onMoveDisplacedTransitionChanged: console.log("move displaced")
        onPopulateTransitionChanged: console.log("populate")
        onRemoveTransitionChanged: console.log("remove")
        onRemoveDisplacedTransitionChanged: console.log("remove displaced")
        section.onSectionsChanged: console.log("sections")
    }
    Transition { id: transition }
    PathView { onSnapPositionChanged: console.log("snap") }

    Component.onCompleted: {
        const say = (what, f) => { console.log("--", what); f(); };
        say("image", () => { image.width = 60; image.height = 70; });
        say("scale", () => { stretch.xScale = 2; stretch.yScale = 3; stretch.xScale = 2; stretch.origin.x = 4; });
        say("animations", () => { spring.loops = 3; spring.damping = 0.3; animator.target = root; });
        say("grid", () => {
            grid.horizontalItemAlignment = Grid.AlignRight;
            grid.verticalItemAlignment = Grid.AlignBottom;
        });
        say("validators", () => { whole.locale = "de_DE"; whole.locale = "de_DE"; real.locale = "fr_FR"; });
        say("palette", () => { colors.colorGroup = SystemPalette.Disabled; });
        say("binding", () => { binding.target = grid; });
        say("path", () => { line.strokeWidth = 4; line.strokeColor = "red"; line.dashPattern = [1, 2]; line.startX = 4; });
        say("mesh", () => { mesh.resolution = Qt.size(3, 3); });
        say("borders", () => { frame.border.left = 4; frame.border.top = 5; });
        say("layer", () => { layered.layer.samplerName = "x"; layered.layer.textureSize = Qt.size(4, 4); });
        say("transitions", () => {
            for (const name of ["add", "addDisplaced", "displaced", "move", "moveDisplaced", "populate", "remove",
                "removeDisplaced"])
                list[name] = transition;
            list.add = null;
            list.section.property = "x";
        });
        done = true;
    }
}
