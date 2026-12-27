import QtQuick

Item {
    id: root
    property bool done: false

    readonly property var made: ["ColorSpace", "DragAxis", "EventPoint", "GestureEvent", "ImageBase", "InputDevice",
        "ItemView", "PaintedItem", "PointerDevice", "SafeArea", "ScreenInfo", "ShaderEffectMesh", "TextDocument",
        "TextSelection", "BorderImageMesh", "FontInfo", "Shear", "PathInterpolator"]

    Component.onCompleted: {
        for (const name of made) {
            try {
                Qt.createQmlObject("import QtQuick\n" + name + " {}", root, "made").destroy();
                console.log(name, "made");
            } catch (e) {
                console.log(e.qmlErrors[0].message);
            }
        }
        console.log(ColorSpace.SRgb, ColorSpace.ProPhotoRgb, PaintedItem.FramebufferObject, PaintedItem.FastFBOResizing);
        console.log(ItemView.StrictlyEnforceRange, ItemView.Contain, ItemView.VerticalFlick, BorderImageMesh.Round);
        console.log(Item.ItemHasContents, Item.ItemSceneChange, Item.DynamicMutabilityGroup, root.mutabilityGroup);
        console.log(Drag.XandYAxis, PointerDevice.Finger, InputDevice.TouchPad, Font.StyleOblique);
        console.log(typeof root.update(), BorderImageMesh.Stretch);
        done = true;
    }
}
