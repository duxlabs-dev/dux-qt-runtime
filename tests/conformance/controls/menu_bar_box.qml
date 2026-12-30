import QtQuick
import QtQuick.Controls.Basic
Item {
    DialogButtonBox {
        id:box
        standardButtons: DialogButtonBox.Ok | DialogButtonBox.Cancel | DialogButtonBox.Help
        Button {id:custom; text:"mine"; DialogButtonBox.buttonRole: DialogButtonBox.ApplyRole}
        onClicked: b=>console.log("clicked",b.text)
        onAccepted:console.log("accepted")
        onApplied:console.log("applied")
    }
    MenuBar {
        id: bar
        Menu {id:file;title:"File"}
        Menu {id:edit;title:"Edit"}
    }
    Component.onCompleted:{
        console.log(box.count,box.position,box.alignment,box.buttonLayout,box.defaultStandardButton,box.defaultButton===null)
        console.log(custom.DialogButtonBox.buttonBox===box,custom.DialogButtonBox.buttonRole)
        for(let i=0;i<box.count;++i)console.log(box.itemAt(i).text,box.itemAt(i).DialogButtonBox.buttonRole)
        box.standardButton(DialogButtonBox.Ok).click()
        custom.click()
        console.log(bar.count,bar.menus.length,bar.menuAt(0)===file,bar.itemAt(1).text,bar.itemAt(1).menu===edit,bar.itemAt(0).menuBar===bar,bar.currentIndex)
        let a=bar.takeMenu(0); console.log(a===file,bar.count,bar.menuAt(0)===edit)
        bar.addMenu(a);console.log(bar.count,bar.menuAt(1).title)
        Qt.quit()
    }
}
