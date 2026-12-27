import QtQuick
import QtWebSockets

// A server that stops has let go of its port at once.
Item {
    WebSocketServer {
        id: server

        port: 10000 + Math.floor(Math.random() * 20000)
        onErrorStringChanged: errorString => {
            if (errorString)
                port = 10000 + Math.floor(Math.random() * 20000);
        }
    }
    WebSocketServer {
        id: other

        port: server.port
        onErrorStringChanged: errorString => console.log("error", errorString)
    }

    Component.onCompleted: {
        server.listen = true;
        for (let i = 0; i < 100; i++) {
            server.listen = false;
            other.listen = true;
            other.listen = false;
            server.listen = true;
        }
        console.log(server.listen, other.listen, server.errorString === "", other.errorString === "");
        Qt.quit();
    }
}
