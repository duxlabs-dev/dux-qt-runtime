import QtQuick
import QtWebSockets

// Both ends of a conversation, step by step: each takes what it waits for as its start. Two that run at once
// must not meet, so one looks for a free port. The system's choice doesn't do: Qt stops listening on that.
Item {
    id: root

    property int step: 0
    property var peer

    function plain(url) {
        return String(url).replace(":" + server.port, ":PORT");
    }

    function anyPort() {
        return 10000 + Math.floor(Math.random() * 20000);
    }

    function next(expected) {
        if (expected !== step)
            return;
        step++;
        console.log("-- step", step);
        switch (step) {
        case 1:
            console.log(socket.sendTextMessage("early"), socket.status);
            server.listen = true;
            socket.url = server.url + "/some/path?x=1";
            socket.active = true;
            console.log("connecting", socket.status === WebSocket.Connecting);
            break;
        case 2:
            console.log(socket.sendTextMessage("héllo"));
            break;
        case 3:
            console.log(socket.sendBinaryMessage(new Uint8Array([1, 65, 3]).buffer));
            break;
        case 4:
            socket.ping("abc");
            break;
        case 5:
            other.active = true;
            break;
        case 6:
            console.log(server.listen, busy.listen);
            busy.listen = true;
            socket.active = false;
            break;
        case 7:
            nobody.active = true;
            break;
        case 8:
            nobody.url = "http://127.0.0.1:1/";
            Qt.quit();
        }
    }

    WebSocketServer {
        id: server

        port: root.anyPort()
        name: "Test"
        supportedSubprotocols: ["x", "chat"]
        onListenChanged: listen => console.log("listen", listen)
        onErrorStringChanged: errorString => {
            if (errorString)
                port = root.anyPort();
        }
        onClientConnected: socket => {
            console.log("client", socket.status, socket.active, root.plain(socket.url), JSON.stringify(socket.negotiatedSubprotocol), socket.requestedSubprotocols);
            socket.textMessageReceived.connect(message => socket.sendTextMessage("echo " + message));
            socket.binaryMessageReceived.connect(message => socket.sendBinaryMessage(message));
        }
    }

    WebSocketServer {
        id: busy

        port: server.port
        onErrorStringChanged: errorString => console.log("busy", errorString)
    }

    WebSocket {
        id: socket

        requestedSubprotocols: ["zip", "chat"]
        onStatusChanged: status => {
            console.log("status", status, active, JSON.stringify(errorString));
            if (status === WebSocket.Closed)
                Qt.callLater(root.next, 6);
        }
        onActiveChanged: active => console.log("active", active)
        onErrorStringChanged: errorString => console.log("error", errorString)
        onNegotiatedSubprotocolChanged: {
            console.log("negotiated", negotiatedSubprotocol);
            if (negotiatedSubprotocol)
                root.next(1);
        }
        onTextMessageReceived: message => {
            console.log("text", message);
            root.next(2);
        }
        onBinaryMessageReceived: message => {
            console.log("binary", message.byteLength, new Uint8Array(message)[1]);
            root.next(3);
        }
        onPong: (elapsedTime, payload) => {
            console.log("pong", elapsedTime < 5000, payload);
            root.next(4);
        }
    }

    WebSocket {
        id: other

        url: server.url
        requestedSubprotocols: ["zip"]
        onStatusChanged: status => {
            console.log("other", status, JSON.stringify(negotiatedSubprotocol));
            if (status === WebSocket.Open)
                Qt.callLater(root.next, 5);
        }
    }

    WebSocket {
        id: nobody

        url: "ws://127.0.0.1:1/"
        onStatusChanged: status => {
            console.log("nobody", status, errorString);
            if (status === WebSocket.Error)
                Qt.callLater(root.next, 7);
        }
        onErrorStringChanged: errorString => console.log("nobody", errorString)
    }

    Component.onCompleted: {
        for (const name of ["url", "status", "active", "errorString", "negotiatedSubprotocol", "requestedSubprotocols"])
            console.log(name, JSON.stringify(socket[name]));
        for (const name of ["url", "host", "name", "listen", "accept", "errorString", "supportedSubprotocols"])
            console.log(name, root.plain(JSON.stringify(server[name])));
        next(0);
    }
}
