import QtQuick
import QtWebSockets

// A server without a port tells which one it got.
Item {
    WebSocketServer {
        id: server

        port: 0
        onPortChanged: port => console.log("port", port > 0)
        onUrlChanged: url => console.log("url", String(url).replace(server.port, "PORT"))
        onListenChanged: listen => console.log("listen", listen)
    }
    WebSocketServer {
        id: other

        port: server.port
        onPortChanged: port => console.log("other", port === server.port)
        onErrorStringChanged: errorString => console.log(errorString)
    }

    Component.onCompleted: {
        console.log(server.port, server.url);
        server.listen = true;
        console.log(String(server.url).replace(server.port, "PORT"));
        other.listen = true;
        server.host = "localhost";
        Qt.quit();
    }
}
