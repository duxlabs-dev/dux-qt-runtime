from pathlib import Path
from qt import make

rules = dict(l="left:ref.left", r="right:ref.right", c="horizontalCenter:ref.horizontalCenter",
             t="top:ref.top", b="bottom:ref.bottom", v="verticalCenter:ref.verticalCenter",
             a="baseline:ref.baseline", f="fill:ref", m="centerIn:ref")
with Path(__file__).with_suffix(".txt").open("w") as out:
    for order in ["l","r","c","lr","lc","rc","t","b","v","tb","tv","bv","a","f","m","mf","lrtb","lrc","clr","at","ta"]:
        for align in [0,1]:
            anchors = "; ".join(rules[key] for key in order)
            obj = make(f'''Item {{
                Item {{ id: ref; x: 11; y: 13; width: 101; height: 53; baselineOffset: 20 }}
                Item {{
                    objectName: "test"; x: 2; y: 4; width: 21; height: 11; baselineOffset: 4
                    anchors {{
                        {anchors}
                        leftMargin: 3; rightMargin: 5; topMargin: 2; bottomMargin: 8
                        horizontalCenterOffset: 4; verticalCenterOffset: -1; baselineOffset: 3
                        alignWhenCentered: {str(bool(align)).lower()}
                    }}
                }}
            }}''')
            child = obj.childItems()[1]
            print(order, align, child.x(),child.y(),child.width(),child.height(),file=out)
