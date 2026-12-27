import QtQuick
import QtQml.Models
import QtQuick.Particles

Window {
    visible: true
    width: 100; height: 100
    property var input: ["wait 50", "call a", "wait 50", "call b", "wait 50"]
    function a() {
        lv.add = tr; lv.addDisplaced = tr; lv.displaced = tr; lv.move = tr; lv.moveDisplaced = tr; lv.populate = tr; lv.remove = tr; lv.removeDisplaced = tr;
        ag.frameWidth = 3; an.loops = 4; dm.filterOnGroup = "persistedItems"; iv.locale = "de_DE"; dv.locale = "de_DE";
        ip.source = "visual_image/sample.png"; ip.colorTable = "visual_image/sample.png"; ip.opacityTable = "visual_image/sample.png"; ip.sizeTable = "visual_image/sample.png"; td.proportionalMagnitude = true;
        pv.currentIndex = 1; g.horizontalItemAlignment = Grid.AlignRight; g.verticalItemAlignment = Grid.AlignBottom;
        other.horizontalItemAlignment = Grid.AlignRight;
    }
    function b() { lv.section.property = "name"; dm.items.includeByDefault = false; }
    Transition { id: tr }
    ListView { id: lv
        onAddTransitionChanged: console.log("add"); onAddDisplacedTransitionChanged: console.log("addDisplaced"); onDisplacedTransitionChanged: console.log("displaced")
        onMoveTransitionChanged: console.log("move"); onMoveDisplacedTransitionChanged: console.log("moveDisplaced"); onPopulateTransitionChanged: console.log("populate")
        onRemoveTransitionChanged: console.log("remove"); onRemoveDisplacedTransitionChanged: console.log("removeDisplaced")
        section.onPropertyChanged: console.log("property")
    }
    AnimatedSprite { id: ag; frameWidth: 2; onFrameWidthChanged: console.log("fw") }
    NumberAnimation { id: an; onLoopCountChanged: console.log("loops") }
    
    IntValidator { id: iv; onLocaleNameChanged: console.log("int locale") }
    DoubleValidator { id: dv; onLocaleNameChanged: console.log("double locale") }
    DelegateModel { id: dm; model: 3; delegate: Item {}
        onFilterGroupChanged: console.log("filter");
        items.onDefaultIncludeChanged: console.log("include") }
    ImageParticle { id: ip; onImageChanged: console.log("image"); onColortableChanged: console.log("color"); onOpacitytableChanged: console.log("opacity"); onSizetableChanged: console.log("size") }
    TargetDirection { id: td; onProprotionalMagnitudeChanged: console.log("prop") }
    PathView { id: pv; model: 2; path: Path { PathLine { x: 50; y: 50 } }
        delegate: Item { required property int index; width: 5; height: 5; PathView.onCurrentItemChanged: console.log("current", index, PathView.isCurrentItem); PathView.onPathChanged: console.log("on path", index) } }
    Grid { id: other; onEffectiveHorizontalAlignmentChanged: console.log("effective") }
    Grid { id: g; onHorizontalAlignmentChanged: console.log("h"); onVerticalAlignmentChanged: console.log("v") }
}
