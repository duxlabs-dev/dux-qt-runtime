import QtQuick
Item{
    TreeView{
        id:tree
        width:200;height:120
        model: ListModel {ListElement { label: "a" } ListElement { label: "b" }}
        delegate:Item{
            required property int row
            required property int depth
            required property bool isTreeNode
            required property bool hasChildren
            required property bool expanded
            implicitWidth:70;implicitHeight:16
        }
    }
    Component.onCompleted:{
        tree.forceLayout()
        console.log(tree.rows,tree.columns,tree.currentRow,tree.currentColumn,tree.selectionBehavior,tree.depth(1),tree.isExpanded(1),tree.rootIndex.valid)
        let d=tree.itemAtCell(Qt.point(0,1))
        if (d)console.log(d.row,d.depth,d.isTreeNode,d.hasChildren,d.expanded)
        console.log(TableView.AlignLeft,TableView.AlignTop,TableView.AlignRight,TableView.AlignBottom,TableView.AlignHCenter,TableView.AlignVCenter,TableView.Visible,TableView.Contain)
        Qt.quit()
    }
}
