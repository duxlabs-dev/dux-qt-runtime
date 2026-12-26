"""Usage: python layout.py /path/to/tests/conformance/quick"""
from pathlib import Path
from random import Random
import re
import sys
from qt import make

rng = Random(1943)
out = Path(__file__).with_suffix(".txt").open("w")
# Query the attached properties in QML; they have no PySide wrapper.
def record(label,body):
    kind = body.split("Layout")[0]
    if kind=="Stack":
        body=body.replace("id: group", "id: group; currentIndex: 1")
    obj=make("import QtQuick.Layouts\n"+body[:-1]+'''
    function hints(i) {
        let c = children[i]
        return [c.Layout.minimumWidth,c.Layout.preferredWidth,c.Layout.maximumWidth,c.Layout.fillWidth,
            c.Layout.horizontalStretchFactor,c.Layout.minimumHeight,c.Layout.preferredHeight,
            c.Layout.maximumHeight,c.Layout.fillHeight,c.Layout.verticalStretchFactor,
            c.Layout.leftMargin,c.Layout.topMargin,c.Layout.rightMargin,c.Layout.bottomMargin,
            c.Layout.alignment, c.Layout.column,c.Layout.row,c.Layout.columnSpan,c.Layout.rowSpan,
            c.baselineOffset]
    }
}''')
    obj.ensurePolished()
    def number(k,default):
        m=re.search(r'\b'+k+r': (\d+)',body)
        return int(m[1]) if m else default
    sp=number("spacing",5)
    print(label,kind,int("RightToLeft" in body or "LayoutMirroring.enabled: true" in body),
          number("columns",0),number("rows",0),int("TopToBottom" in body),
          number("columnSpacing",sp),number("rowSpacing",sp),
          int("uniformCellWidths: true" in body or "uniformCellSizes: true" in body and kind=="Row"),
          int("uniformCellHeights: true" in body or "uniformCellSizes: true" in body and kind=="Column"),
          obj.width(),obj.height(),obj.implicitWidth(),obj.implicitHeight(),len(obj.childItems()),file=out)
    for i,item in enumerate(obj.childItems()):
        item.ensurePolished()
        hints=obj.hints(i).toVariant()
        for k in [3,8]:
            hints[k]=int(hints[k])
        if kind=="Stack" and "Layout.fillWidth: false" not in body:
            hints[3]=hints[8]=1
        if "Layout.column:" not in body or i >= body.count("Layout.column:"):
            hints[15]=hints[16]=-1
        print(int(item.isVisible()),item.implicitWidth(),item.implicitHeight(),*hints,item.x(),item.y(),item.width(),item.height(),file=out)

    if label.startswith("tree") and int(label[4:]) % 3 == 0:
        inner = obj.childItems()[0]
        print(label+"inner","Row",0,0,0,0,2,2,0,0,inner.width(),inner.height(),inner.implicitWidth(),inner.implicitHeight(),2,file=out)
        for c in inner.childItems():
            print(1,c.implicitWidth(),c.implicitHeight(),0,-1,"inf",1,-1,0,-1,"inf",1,-1,0,0,0,0,0,-1,-1,1,1,0,c.x(),c.y(),c.width(),c.height(),file=out)

for path in sorted(Path(sys.argv[1]).glob("layout_*.qml")):
    if path.stem=="layout_defaults":
        obj=make("import QtQuick.Layouts\nItem {function defaults() { return [Layout.minimumWidth,Layout.preferredWidth,Layout.maximumWidth,Layout.fillWidth,Layout.horizontalStretchFactor] }}")
        Path(__file__).with_suffix(".defaults").write_text(" ".join(str(int(x)) if isinstance(x,bool) else str(x) for x in obj.defaults().toVariant())+"\n")
        continue
    body=path.read_text().split("visible: true\n")[1].split("    Timer {")[0].strip()
    record(path.stem,body)
for n in range(120):
    kind=rng.choice(["Row","Column","Grid"])
    count=rng.randint(2,5)
    props="columns: 2; columnSpacing: 3; rowSpacing: 4" if kind=="Grid" else f"spacing: {rng.randrange(7)}"
    children=[]
    for i in range(count):
        w,h=rng.randint(6,34),rng.randint(5,20)
        fw,fh=rng.choice(["true","false"]),rng.choice(["true","false"])
        inset=rng.randrange(4)
        align=rng.choice(["Qt.AlignCenter","Qt.AlignRight | Qt.AlignTop","Qt.AlignLeft | Qt.AlignBottom"])
        spec=f"Layout.fillWidth: {fw}; Layout.fillHeight: {fh}; Layout.margins: {inset}; Layout.alignment: {align}"
        if i==0 and n%3==0:
            children.append(f'''RowLayout {{ spacing: 2; {spec}
                Item {{ implicitWidth: {w}; implicitHeight: {h}; Layout.fillWidth: true; Layout.fillHeight: true }}
                Item {{ implicitWidth: 8; implicitHeight: 5; Layout.fillWidth: true; Layout.fillHeight: true }}
            }}''')
        else:
            children.append(f"Item {{ implicitWidth: {w}; implicitHeight: {h}; {spec} }}")
    record(f"tree{n}",f"{kind}Layout {{ width: {rng.randrange(245,400)}; height: {rng.randrange(165,260)}; {props}\n"+'\n'.join(children)+"\n}")

# Alternate shrink and expansion. Include finite caps and a third track.
for n in range(80):
    widths=[rng.randrange(12,55) for _ in range(3)]
    children = []
    for w in widths:
        lo = rng.randrange(w//2)
        high = rng.randrange(w+1,110)
        children.append(f'''Item {{ implicitWidth: {w}; implicitHeight: 20; Layout.fillWidth: true
            Layout.minimumWidth: {lo}; Layout.maximumWidth: {high} }}''')
    width = rng.randrange(40, sum(widths)+6) if n%2==0 else rng.randrange(sum(widths)+6,300)
    record(f"bounds{n}",f"RowLayout {{ width: {width}; height: 40; spacing: 3\n"+'\n'.join(children)+"\n}")
out.close()
