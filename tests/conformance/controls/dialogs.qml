import QtQuick
import QtQuick.Dialogs
Item {
    ColorDialog {id: c}
    FontDialog {id: f}
    MessageDialog {id:m; title:"Question"; text:"Really?"; buttons:MessageDialog.Yes | MessageDialog.No}
    Component.onCompleted:{
        console.log(c.selectedColor,c.options,c.visible,c.popupType,c.flags,c.modality)
        c.selectedColor="#ff0088";console.log(c.selectedColor,c.result)
        console.log(f.options,f.flags,f.modality,f.popupType,f.visible)
        console.log(m.visible,m.result,m.title,m.text,m.buttons,m.popupType)
        console.log(ColorDialog.ShowAlphaChannel,ColorDialog.NoButtons,ColorDialog.DontUseNativeDialog,ColorDialog.NoEyeDropperButton)
        console.log(FontDialog.NoButtons,FontDialog.DontUseNativeDialog,FontDialog.ScalableFonts,FontDialog.NonScalableFonts,FontDialog.MonospacedFonts,FontDialog.ProportionalFonts)
        Qt.quit()
    }
}
