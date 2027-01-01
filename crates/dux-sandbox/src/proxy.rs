//! How a worker without a network reaches the hosts it was given.

use std::io;
use std::net::TcpListener;
use std::os::fd::OwnedFd;

use crate::reactor::{Key, Scope, What};

/// The shell's end.
pub struct Proxy {
    _scope: Scope,
    _requests: OwnedFd,
    _hosts: Vec<String>,
}

impl Proxy {
    pub fn new(scope: Scope, requests: OwnedFd, hosts: Vec<String>) -> io::Result<Self> {
        Ok(Self { _scope: scope, _requests: requests, _hosts: hosts })
    }

    pub fn happened(&mut self, _key: Key, _what: What) {}
}

/// The worker's end: a listener on its own loopback, and a pipe for each connection between that and the shell.
pub struct ProxyRelay {
    _scope: Scope,
    _listener: TcpListener,
    _requests: OwnedFd,
}

impl ProxyRelay {
    pub fn new(scope: Scope, listener: TcpListener, requests: OwnedFd) -> io::Result<Self> {
        Ok(Self { _scope: scope, _listener: listener, _requests: requests })
    }

    pub fn happened(&mut self, _key: Key, _what: What) {}
}
