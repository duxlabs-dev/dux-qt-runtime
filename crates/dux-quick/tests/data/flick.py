from pathlib import Path
from PySide6.QtCore import QPoint, QPointF, Qt, QVariantAnimation, QAbstractAnimation
from PySide6.QtGui import QWheelEvent
from PySide6.QtTest import QTest
from qt import app, make, QQuickItem

out = Path(__file__).with_suffix(".txt").open("w")
window=make('''Window { width:200; height:200; visible:true
    Flickable { objectName:"view"; width:200; height:200; contentHeight:3000; contentY:500 }
}''')
app.processEvents()
v=window.findChild(QQuickItem,"view")
print("defaults",v.property("maximumFlickVelocity"),v.property("flickDeceleration"),
      app.styleHints().startDragDistance(),app.styleHints().wheelScrollLines(),file=out)
stamp=0
def wheel(pixel,angle,phase):
    global stamp
    event=QWheelEvent(QPointF(50,50),QPointF(50,50),QPoint(0,pixel),QPoint(0,angle),
                      Qt.NoButton,Qt.NoModifier,phase,False,
                      Qt.MouseEventSynthesizedBySystem if pixel else Qt.MouseEventNotSynthesized)
    stamp+=16 if pixel else 500
    event.setTimestamp(stamp)
    app.sendEvent(window,event)
    QTest.qWait(20 if pixel else 480)
for angle in [-120,-240,60,240]:
    start=v.property("contentY")
    wheel(0,angle,Qt.NoScrollPhase)
    print("wheel",angle,v.property("contentY")-start,file=out)
wheel(0,0,Qt.ScrollBegin)
for px in [-2,-5,-8,-10,-16,12]:
    start=v.property("contentY")
    wheel(px,px,Qt.ScrollUpdate)
    print("pixel",px,v.property("contentY")-start,file=out)
wheel(0,0,Qt.ScrollEnd)
for start in [500,0]:
    v.setProperty("contentY",start)
    QTest.mousePress(window,Qt.LeftButton,Qt.NoModifier,QPoint(60,50))
    for dy in [2,10,11,12,18,25,50,80,100]:
        QTest.mouseMove(window,QPoint(60,50+dy),5)
        print("drag",start,dy,int(v.property("dragging")),v.property("contentY"),file=out)
    QTest.mouseRelease(window,Qt.LeftButton,Qt.NoModifier,QPoint(60,150))
    QTest.qWait(700)
for start,speed in [(500,300),(10,500),(-40,0),(500,3000)]:
    v.setProperty("contentY",start)
    if speed:
        v.flick(0,speed)
    else:
        v.returnToBounds()
    clock=QVariantAnimation()
    clock.setDuration(480)
    clock.start()
    last=0
    while clock.state()==QAbstractAnimation.Running:
        app.processEvents()
        if last!=clock.currentTime():
            last=clock.currentTime()
            print("motion",start,speed,last,v.property("contentY"),file=out)

out.close()
