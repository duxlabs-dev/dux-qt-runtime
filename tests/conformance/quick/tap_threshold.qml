import QtQuick
Item {
 TapHandler { id: t }
 Component.onCompleted:{
  for(let n of [NaN,Infinity,-Infinity,-1,0,0.0007,0.1234,0.1236,1e100]){
    t.longPressThreshold=n
    console.log(n,t.longPressThreshold)
  }
  Qt.quit()
 }
}
