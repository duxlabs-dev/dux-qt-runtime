from qt import make
from pathlib import Path
with Path(__file__).with_suffix(".txt").open("w") as out:
    for kind in ["Row","Column","Grid","Flow"]:
        for vertical in range(2 if kind in ("Grid","Flow") else 1):
            for rtl in range(1 if kind=="Column" else 2):
                for mask in [0,1,2,3,4]:
                    opts = "layoutDirection: Qt.RightToLeft" if rtl else ""
                    if kind in ("Grid","Flow"):
                        opts += ("\nflow: "+kind+".TopToBottom") if vertical else ""
                    if kind=="Grid":
                        opts += "\ncolumns: 2; rows: 2; columnSpacing: 4; rowSpacing: 6"
                    body=f'''{kind} {{
                        width: 62; height: 44; spacing: 3
                        leftPadding: 4; rightPadding: 8; topPadding: 2; bottomPadding: 6
                        {opts}
                        Item {{ width: 22; height: 11; visible: {str(not mask&1).lower()} }}
                        Item {{ width: {0 if mask&2 else 25}; height: 16 }}
                        Item {{ width: 30; height: 15; visible: {str(not mask&4).lower()} }}
                    }}'''
                    o=make(body)
                    o.forceLayout()
                    print(kind,vertical,rtl,mask,o.implicitWidth(),o.implicitHeight(),
                          *(v for item in o.childItems() for v in (item.x(),item.y())),file=out)

from qt import app
group = make('''Row {
    property string log: ""
    id: group
    populate: Transition { ScriptAction { script: group.log += "P" } }
    add: Transition { ScriptAction { script: group.log += "A" } }
    move: Transition { ScriptAction { script: group.log += "M" } }
    Item {width:10;height:10}
    Item {width:10;height:10; visible:false}
    Item {width:10;height:10}
}''')
with Path(__file__).with_suffix(".transitions").open("w") as out:
    for visible in [False, True, False]:
        group.childItems()[1].setVisible(visible)
        group.forceLayout()
        app.processEvents()
        print(group.property("log"),file=out)
