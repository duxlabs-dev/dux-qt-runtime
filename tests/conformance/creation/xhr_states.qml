import QtQuick

// What a request says before and without an answer, with the constants code compares `readyState` to.
Item {
    function tell(name, f) {
        try {
            console.log(name, JSON.stringify(f()));
        } catch (e) {
            console.log(name, e, e.code, e instanceof Error);
        }
    }

    Component.onCompleted: {
        const names = ["UNSENT", "OPENED", "HEADERS_RECEIVED", "LOADING", "DONE"];
        const x = new XMLHttpRequest();
        console.log(names.map(n => XMLHttpRequest[n]), names.map(n => x[n]));
        const read = () => {
            for (const p of ["readyState", "status", "statusText", "responseText", "response", "responseURL", "responseXML", "responseType"])
                tell(p, () => x[p]);
            tell("header", () => x.getResponseHeader("a"));
            tell("headers", () => x.getAllResponseHeaders());
        };
        read();
        tell("send", () => x.send());
        tell("set header", () => x.setRequestHeader("a", "b"));
        tell("open none", () => x.open());
        tell("open one", () => x.open("GET"));
        tell("open odd", () => x.open("ODD", "http://127.0.0.1:1/"));
        tell("open", () => x.open("get", "http://127.0.0.1:1/"));
        read();
        tell("set header", () => x.setRequestHeader("a", "b"));
        tell("set half", () => x.setRequestHeader("a"));
        tell("mime", () => x.overrideMimeType("text/plain"));
        tell("abort", () => x.abort());
        tell("state", () => x.readyState);

        const local = new XMLHttpRequest();
        local.open("PUT", Qt.resolvedUrl("xhr_states.txt"));
        tell("put", () => local.send("text"));
        tell("again", () => local.send("text"));

        // Refused at once, by a port nobody listens on.
        const sync = new XMLHttpRequest();
        sync.open("GET", "http://127.0.0.1:1/", false);
        sync.onreadystatechange = () => console.log("sync", sync.readyState, sync.status);
        sync.onerror = () => console.log("sync error");
        sync.onloadend = () => console.log("sync end");
        sync.send();
        console.log(sync.readyState, sync.status, JSON.stringify(sync.statusText));

        const later = new XMLHttpRequest();
        later.onreadystatechange = () => {
            console.log("state", later.readyState);
            if (later.readyState === XMLHttpRequest.DONE)
                console.log("done", later.status, JSON.stringify(later.responseText));
        };
        later.onload = () => console.log("load");
        later.onerror = () => console.log("error");
        later.onloadend = () => {
            console.log("end");
            Qt.quit();
        };
        later.open("GET", "http://127.0.0.1:1/");
        later.send();
        tell("later", () => later.setRequestHeader("a", "b"));
    }
}
