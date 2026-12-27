import QtQml
import Qt.labs.qmlmodels
TableModel {
    TableModelColumn { display:"name"; edit:"x" }
    TableModelColumn { display:"cost" }
    rows: [{name:"A",cost:1,x:true}]
    Component.onCompleted: {
        appendRow({name:"B",x:1})
        appendRow({name:"C",cost:"2"})
        appendRow({name:3,cost:4,x:false})
        appendRow({name:"D"})
        appendRow({x:4,name:"D",cost:"abc"})
        console.log(rowCount)
        for(let i=0;i<rowCount;i++)console.log(getRow(i).name,getRow(i).cost)
        let i=index(0,1)
        console.log(setData(i,"abc"),data(i))
        console.log(setData(i,"30"),data(i),typeof data(i))
        console.log(setData(i,"xyz"),data(i),typeof data(i))
        Qt.quit()
    }
}
