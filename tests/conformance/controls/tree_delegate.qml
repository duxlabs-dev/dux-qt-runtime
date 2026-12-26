import QtQuick
import QtQuick.Controls.Basic
import Qt.labs.qmlmodels
Item {
    TreeView {
        id: tree
        width: 160; height: 100
        model: TreeModel {
            TableModelColumn { display: "title" }
            rows: [{title:"One",rows:[{title:"Two"}]}]
        }
        delegate: TreeViewDelegate {
            implicitHeight: 24; implicitWidth: 140
        }
    }
    Component.onCompleted: {
        tree.forceLayout()
        tree.expand(0)
        tree.forceLayout()
        for (let i=0;i<tree.rows;i++) {
            let cell=tree.itemAtCell(Qt.point(0,i))
            console.log(cell.treeView===tree,cell.text,cell.depth,cell.hasChildren,cell.expanded,cell.current,cell.selected,cell.editing)
        }
        Qt.quit()
    }
}
