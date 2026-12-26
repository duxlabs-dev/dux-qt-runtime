import QtQuick
import QtQuick.Controls.Fusion
Item {
 Button {id:b}
 Component.onCompleted: {
  let p=b.palette
  console.log(Fusion.topShadow,Fusion.innerContrastLine,Fusion.lightShade,Fusion.darkShade)
  console.log(Fusion.highlight(p),Fusion.highlightedOutline(p),Fusion.outline(p),Fusion.buttonColor(p,false,false,false),Fusion.grooveColor(p))
  console.log(Fusion.gradientStart(p.button),Fusion.gradientStop(p.button))
  Qt.quit()
 }
}
