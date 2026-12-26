import QtQuick
import QtQuick.Controls.Material
Item {
  id: root
  Button { id: b }
  function report() {
    console.log(b.Material.theme,b.Material.primary,b.Material.accent,b.Material.background,b.Material.foreground,b.Material.elevation,b.Material.roundedScale,b.Material.containerStyle)
  }
  Component.onCompleted: {
    console.log(Material.Light,Material.Dark,Material.System,Material.Red,Material.Blue,Material.Pink,Material.Shade500,Material.ShadeA200,Material.Filled,Material.Outlined)
    report()
    Material.theme=Material.Dark
    report()
    Material.accent=Material.Blue
    Material.primary=Material.Red
    report()
    Material.background="#123456"
    Material.foreground="orange"
    report()
    console.log(Material.color(Material.Teal),Material.color(Material.Red,Material.Shade100))
    Qt.quit()
  }
}
