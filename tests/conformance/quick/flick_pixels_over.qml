import QtQuick

// Two fingers that push past an end: how far the content follows, which depends on how fast they are.
Window {
    id: win
    visible: true; width: 200; height: 200
    property string log
    function at() { return Math.round(f.contentY * 10) / 10 }
    property list<string> input: {
        const all = [];
        const push = (by, times) => { all.push("wheel 50 50 0 0 0 0 begin"); for (let i = 0; i < times; i++) all.push(`wheel 50 50 0 ${by * 2} 0 ${by} update`) };
        const end = () => all.push("call show", "wheel 50 50 0 0 0 0 end", "wait 600", "call rest");
        push(10, 6); end(); push(60, 6); end(); push(200, 4); end();
        push(60, 3); all.push("wheel 50 50 0 -20 0 -10 update", "wheel 50 50 0 -20 0 -10 update"); end();
        push(60, 4); all.push("wheel 50 50 0 20 0 10 update", "wheel 50 50 0 20 0 10 update", "wheel 50 50 0 200 0 100 update"); end();
        return all;
    }
    function show() { console.log(log); log = "" }
    function rest() { console.log("rests at", at()); log = "" }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000; contentY: 0
        onContentYChanged: win.log += win.at() + " "
    }
}
