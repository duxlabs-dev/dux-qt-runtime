import QtQuick
import QtQuick.Templates as T
import QtQuick.Controls.Basic as B
Item {
    T.TextField {id:a}
    T.TextArea {id:b}
    B.TextField {id:c}
    B.TextArea {id:d}
    Component.onCompleted:{
        for (let field of [a,b,c,d])
            console.log(field.padding,field.leftPadding,field.rightPadding,field.topPadding,field.bottomPadding,field.background===null,field.implicitBackgroundWidth,field.implicitBackgroundHeight,field.color,field.placeholderTextColor,field.selectByMouse,field.activeFocusOnTab,field.hoverEnabled,field.verticalAlignment,field.focusReason,field.topInset,field.bottomInset)
        for(let x of [a,b,c,d]) console.log(x.selectionColor,x.selectedTextColor,x.focusPolicy,x.persistentSelection,x.wrapMode,x.clip,x.implicitWidth)
        Qt.quit()
    }
}
