import QtQuick
import QtQuick.Controls.Fusion

Button {
    Component.onCompleted: {
        console.log(Fusion.highContrast, Fusion.highlightedText(palette), Fusion.tabFrameColor(palette))
        console.log(Fusion.buttonOutline(palette), Fusion.buttonOutline(palette,true,true), Fusion.buttonOutline(palette,false,false))
        console.log(Fusion.mergedColors("white","black",25), Fusion.mergedColors("white","black"))
        console.log(Fusion.buttonColor(palette,true,false,false), Fusion.buttonColor(palette,false,true,false))
        Qt.quit()
    }
}
