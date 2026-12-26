    // Inserted in a disposable copy of shell.qml. Exercise the application's
    // own actions, delegates and daemon, without exposing a test IPC endpoint.
    Timer {
        id: exercise
        readonly property string home: Quickshell.env("FILES_HOME")
        readonly property string output: Quickshell.env("FILES_SHOTS")
        readonly property string suite: Quickshell.env("FILES_SUITE") || "browse"
        readonly property var steps: ({
            browse: ["home","nested","parent","tab","previous","next","close","grid","columns","list","down","end","first","text","image","jpeg","pdf","archive","symlink","unreadable","search","dismiss","settings","close-settings","chooser","close-chooser","properties"],
            input: ["home","key-down","key-end","key-home","new-tab","close-tab","key-search","escape","reset","drop"],
            menu: ["home","image","menu"],
            jobs: ["source","rename","copy","move","drag","conflict","keep","trash","target"],
            trace: ["home","image","text","pdf","archive","large"],
            speed: ["home","image","text","pdf","archive","large","scroll"]
        })[suite]
        property int index: -1
        property int waits: 0
        property bool grabbing: false
        property bool advancing: false
        property int frame: 0
        property double begin: 0
        property var main: null
        running: true
        interval: 50
        repeat: true
        function capture(label) {
            if (!output || suite==="speed" || suite==="trace") return
            const window=label==="chooser" ? chooserInstances.objectAt(0) : main
            const c=window.contentItem.children
            for (let i=0;i<c.length;i++) {
                if (c[i].isFloatingWindowSurface || (label==="chooser" && c[i].width>0 && c[i].height>0)) {
                    grabbing=true
                    const started=c[i].grabToImage(g=>{
                        if (!g.saveToFile(output+"/"+suite+"-"+label+".png")) console.warn("GRAB FAILED",label)
                        grabbing=false
                    })
                    if (!started) grabbing=false
                    return
                }
            }
        }
        function run(step,p) {
            const w=main, scope=w.opScope, src=home+"/Source/", dest=home+"/Target"
            switch (step) {
            case "home": if (w.currentPath!==home) p.navigate(home); if(suite==="input") p.focusBody(); break
            case "reset": p.selection.clear(); p.body.scrollTo(0); break
            case "nested": w.openPath(home+"/Nested/Sub",false); break
            case "parent": p.up(); break
            case "tab": w.openPath(home+"/Source",true); break
            case "previous": w.actions.runAction("previousTab"); break
            case "next": w.actions.runAction("nextTab"); break
            case "close": w.actions.runAction("closeTab"); p.navigate(home); break
            case "grid": case "columns": case "list": w.actions.runAction(step+"View"); break
            case "down": case "end": case "first":
                p.focusBody()
                p.handleStrayKey({key:step==="first"?Qt.Key_Home:step==="end"?Qt.Key_End:Qt.Key_Down,modifiers:Qt.NoModifier,accepted:false,text:""})
                break
            case "text": case "image": case "jpeg": case "pdf": case "archive": case "symlink": case "unreadable":
                const file=({text:"notes.txt",image:"sunrise.png",jpeg:"portrait.jpg",pdf:"page.pdf",archive:"bundle.zip",symlink:"link.txt",unreadable:"unreadable"})[step]
                p.reveal([home+"/"+file])
                if (suite==="trace") console.warn("SELECTED",Date.now(),file)
                break
            case "search": p.startSearch("notes",null); break
            case "dismiss": p.closeSearch(); break
            case "menu": w.menus.showItemMenu(160,160); break
            case "properties": w.dialogs.showPropertiesFor([home+"/notes.txt"]); break
            case "settings": w.dialogs.openSettings(); break
            case "close-settings": w.dialogs.settingsOpen=false; break
            case "chooser": ChooserService.open({id:"test",method:"open",title:"Select document",currentFolder:home}); break
            case "close-chooser": ChooserService.close("test"); break
            case "source": p.navigate(home+"/Source"); break
            case "rename": FileOpsService.rename(src+"rename.txt","renamed.txt",scope); break
            case "copy": FileOpsService.copy([src+"copy.txt"],dest,scope); break
            case "move": FileOpsService.move([src+"move.txt"],dest,scope); break
            case "drag":
                DragService.begin([src+"drag.txt"],true)
                w.drag.applyDrop(DragService.paths,dest,"copy")
                DragService.end()
                break
            case "conflict": FileOpsService.copy([src+"conflict.txt"],dest,scope); break
            case "keep":
                const job=FileOpsService.jobs.find(j=>j.state==="paused-conflict")
                if(job) FileOpsService.respond(job.id,job.conflict.id,"keepBoth",false)
                else console.warn("NO CONFLICT")
                break
            case "trash": FileOpsService.trash([src+"trash.txt"],scope); break
            case "target": p.navigate(dest); break
            case "large": p.setViewMode("list");p.navigate(home+"/Large"); break
            case "scroll":
                if (Quickshell.env("FILES_REUSE")==="1") p.scroller.reuseItems=true
                interval=16; break
            }
        }
        onTriggered: {
            if (grabbing) {
                if (++waits<100) return
                console.warn("FAILED grab timeout",steps[index])
                grabbing=false
            }
            if (!home || home!==Quickshell.env("HOME")) { running=false; Qt.quit(); return }
            if (!main) main=root.windowObject(1)
            if (!main || !DuxFilesService.subscribed || !main.activePane) return
            const p=main.activePane,d=p.body.directory,v=p.scroller,w=main
            if (index<0 && p.itemTotal===0 && ++waits<100) return
            if (index>=0 && !advancing) {
                const label=steps[index]
                if (label==="large" && d.count<10000 && ++waits<500) {
                    if(suite!=="trace" && !d.loading && d.hasMore) d.loadMore()
                    return
                }
                if (label==="scroll" && frame<120) {
                    v.contentY=Math.round((v.contentHeight-v.height)*frame/119)
                    frame++
                    return
                }
                if (d?.loading && ++waits<100) return
                console.warn("FILES",label,Date.now(),Date.now()-begin,JSON.stringify([
                    w.currentPath.replace(home,"~"),p.viewMode,p.itemTotal,d?.count,w.tabManager.tabs.length,
                    w.tabManager.currentTab,p.selection.count,p.loneEntry?.name??"",Math.round(v?.width??0),
                    p.resultsActive,w.dialogOpen,w.dialogs.settingsOpen,ChooserService.count,FileOpsService.activeCount,
                    Math.round(v?.contentY??0)]))
                capture(label)
                if (grabbing) { advancing=true; waits=0; interval=30; return }
            }
            advancing=false
            if (++index>=steps.length) { running=false; finishFiles.start(); return }
            waits=0
            interval=steps[index]==="large"?50:steps[index]==="drop"?1900:suite==="input"?1100:400
            begin=Date.now()
            console.warn("BEGIN",steps[index],begin)
            try { run(steps[index],p) } catch(e) { console.warn("FAILED",steps[index],String(e)) }
        }
    }
    Timer { id: finishFiles;interval:500;onTriggered:Qt.quit() }
