import QtQuick
import Qt.labs.qmlmodels
Item {
    TreeModel {
        id: model
        TableModelColumn { display: "name" }
        rows: [{name:"A",rows:[{name:"A1"},{name:"A2",rows:[{name:"leaf"}]}]},{name:"B"}]
    }
    TreeView {
        id: tree
        width: 240; height: 240
        model: model
        delegate: Item {
            required property string display
            implicitWidth: 80; implicitHeight: 24
        }
        onExpanded: (row,depth)=>console.log("expand",row,depth)
        onCollapsed: (row,recursive)=>console.log("collapse",row,recursive)
    }
    function show() {
        tree.forceLayout()
        console.log(tree.rows,tree.columns)
        for(let i=0;i<tree.rows;i++) {
            let cell=tree.itemAtCell(Qt.point(0,i))
            if(cell) console.log(i,tree.depth(i),tree.isExpanded(i),cell.display)
        }
    }
    Component.onCompleted: {
        let root=model.index([0],0)
        tree.expand(0)
        model.appendRow(root,{name:"A3"})
        show()
        model.insertRow(1,root,{name:"between"})
        show()
        model.setRow(model.index([0,1],0),{name:"edited"})
        console.log(model.rowCount(root),model.getRow(model.index([0,1],0)).name)
        model.removeRow(model.index([0,2],0))
        show()
        Qt.quit()
    }
}
