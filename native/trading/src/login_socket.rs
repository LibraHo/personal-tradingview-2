//! Local transport for the gateway's existing OpenD operator-login sidecar.
use socket2::{Domain, SockAddr, Socket, Type};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};

#[derive(Debug)]
pub enum Failure {
    /// A failed connect proves that the adapter did not receive the request.
    NotConnected,
    /// After send starts the outcome of a restart may be unknown. Do not retry.
    Unavailable,
}

pub fn exchange(path: &Path, request: &[u8], restart: bool) -> Result<Vec<u8>, Failure> {
    let timeout = Duration::from_secs(if restart { 20 } else { 3 });
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None).map_err(|_| Failure::Unavailable)?;
    socket
        .set_read_timeout(Some(timeout))
        .map_err(|_| Failure::Unavailable)?;
    socket
        .set_write_timeout(Some(timeout))
        .map_err(|_| Failure::Unavailable)?;
    let address = SockAddr::unix(path).map_err(|_| Failure::NotConnected)?;
    socket
        .connect_timeout(&address, timeout)
        .map_err(|_| Failure::NotConnected)?;
    let mut stream = UnixStream::from(std::os::fd::OwnedFd::from(socket));
    stream
        .write_all(request)
        .map_err(|_| Failure::Unavailable)?;

    let mut line = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = stream.read(&mut chunk).map_err(|_| Failure::Unavailable)?;
        if n == 0 || line.len() + n > 400_000 {
            return Err(Failure::Unavailable);
        }
        if let Some(end) = chunk[..n].iter().position(|&b| b == b'\n') {
            line.extend_from_slice(&chunk[..end]);
            return Ok(line);
        }
        line.extend_from_slice(&chunk[..n]);
    }
}
