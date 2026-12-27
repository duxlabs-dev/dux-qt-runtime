import QtQuick
import QtWebSockets

// What becomes of a connection when its url changes to one that can't be connected to.
Item {
    id: root

    property int step: 0

    function anyPort() {
        return 10000 + Math.floor(Math.random() * 20000);
    }

    function show(what) {
        console.log(what, socket.status, JSON.stringify(socket.errorString), JSON.stringify(socket.negotiatedSubprotocol));
    }

    function next() {
        step++;
        console.log("-- step", step);
        switch (step) {
        case 1:
            socket.url = "http://127.0.0.1/";
            socket.active = true;
            show("closed, then http");
            socket.active = false;
            show("inactive");
            socket.url = server.url;
            socket.active = true;
            show("again");
            break;
        case 2:
            socket.url = "http://127.0.0.1/";
            show("open, then http");
            console.log(socket.sendTextMessage("late"));
            show("sent");
            socket.url = server.url;
            show("again");
            break;
        case 3:
            socket.url = "";
            show("open, then empty");
            break;
        case 4:
            socket.url = server.url;
            show("again");
            socket.url = "";
            show("connecting, then empty");
            break;
        case 5:
            socket.url = server.url;
            show("again");
            socket.url = "http://127.0.0.1/";
            show("connecting, then http");
            Qt.quit();
        }
    }

    WebSocketServer {
        id: server

        port: root.anyPort()
        name: "Test"
        supportedSubprotocols: ["chat"]
        onErrorStringChanged: errorString => {
            if (errorString)
                port = root.anyPort();
        }
    }

    WebSocket {
        id: socket

        requestedSubprotocols: ["chat"]
        onStatusChanged: status => {
            root.show("status");
            if (status === WebSocket.Open || status === WebSocket.Closed && root.step === 3)
                Qt.callLater(root.next);
        }
        onErrorStringChanged: errorString => console.log("error", errorString)
        onNegotiatedSubprotocolChanged: console.log("negotiated", negotiatedSubprotocol)
    }

    Component.onCompleted: {
        server.listen = true;
        next();
    }
}
