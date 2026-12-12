//! Nonblocking OpenD TCP connections. One reactor preserves the order of data and callbacks per socket.
use mio::{net::TcpStream, Events, Interest, Poll, Token, Waker};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    net::ToSocketAddrs,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

type Id = usize;
const WAKE: Token = Token(0);
const BATCH: usize = 16;
const CHUNK: usize = 128 * 1024;

pub enum Command {
    Connect {
        id: Id,
        host: String,
        port: u16,
        timeout: Duration,
    },
    Send(Id, Vec<u8>),
    Close(Id, i32),
}
#[derive(Debug)]
pub enum Event {
    Connected(Id),
    ConnectFailed(Id, io::Error),
    TimedOut(Id),
    Received(Id, Vec<u8>),
    Disconnected {
        id: Id,
        reason: i32,
        error: Option<io::Error>,
        connecting: bool,
    },
    Tick(Id),
}
#[derive(Clone)]
pub struct Sender {
    commands: mpsc::Sender<Command>,
    wake: Arc<Waker>,
}
impl Sender {
    pub fn send(&self, cmd: Command) -> io::Result<()> {
        self.commands
            .send(cmd)
            .map_err(|_| io::Error::other("OpenD socket manager closed"))?;
        // Once queued a send is accepted. Every poll also checks the queue after its timeout.
        let _ = self.wake.wake();
        Ok(())
    }
}
struct Peer {
    socket: TcpStream,
    deadline: Option<Instant>,
    writes: VecDeque<Vec<u8>>,
    offset: usize,
    write_watch: bool,
}
pub struct Reactor {
    poll: Poll,
    ready: Events,
    commands: mpsc::Receiver<Command>,
    peers: BTreeMap<Id, Peer>,
    read_again: Vec<Id>,
    tick: Instant,
    scratch: Vec<u8>,
}
impl Reactor {
    pub fn new() -> io::Result<(Sender, Self)> {
        let poll = Poll::new()?;
        let wake = Arc::new(Waker::new(poll.registry(), WAKE)?);
        let (tx, commands) = mpsc::channel();
        Ok((
            Sender { commands: tx, wake },
            Self {
                poll,
                commands,
                peers: BTreeMap::new(),
                ready: Events::with_capacity(128),
                read_again: Vec::new(),
                tick: Instant::now(),
                scratch: vec![0; CHUNK],
            },
        ))
    }
    fn connect(&mut self, id: Id, host: &str, port: u16, timeout: Duration) -> io::Result<()> {
        // The SDK uses AF_INET. DNS is resolved only for the configured endpoint.
        let addr = (host, port)
            .to_socket_addrs()?
            .find(|v| v.is_ipv4())
            .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "no IPv4 address"))?;
        let deadline = Instant::now().checked_add(timeout).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "invalid connection timeout")
        })?;
        let mut socket = TcpStream::connect(addr)?;
        socket2::SockRef::from(&socket).set_recv_buffer_size(1024 * 1024)?;
        self.poll.registry().register(
            &mut socket,
            Token(id),
            Interest::READABLE | Interest::WRITABLE,
        )?;
        self.peers.insert(
            id,
            Peer {
                socket,
                deadline: Some(deadline),
                writes: VecDeque::new(),
                offset: 0,
                write_watch: true,
            },
        );
        Ok(())
    }
    fn disconnect(&mut self, id: Id, reason: i32, error: Option<io::Error>, out: &mut Vec<Event>) {
        if let Some(mut peer) = self.peers.remove(&id) {
            let _ = self.poll.registry().deregister(&mut peer.socket);
            out.push(Event::Disconnected {
                id,
                reason,
                error,
                connecting: peer.deadline.is_some(),
            });
        }
    }
    fn interest(&mut self, id: Id, writable: bool) -> io::Result<()> {
        let peer = self.peers.get_mut(&id).expect("live peer");
        if peer.write_watch != writable {
            let events = if writable {
                Interest::READABLE | Interest::WRITABLE
            } else {
                Interest::READABLE
            };
            self.poll
                .registry()
                .reregister(&mut peer.socket, Token(id), events)?;
            peer.write_watch = writable;
        }
        Ok(())
    }
    fn flush(&mut self, id: Id) -> io::Result<()> {
        let peer = self.peers.get_mut(&id).expect("live peer");
        while let Some(buf) = peer.writes.front() {
            match peer.socket.write(&buf[peer.offset..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    peer.offset += n;
                    if peer.offset == buf.len() {
                        peer.writes.pop_front();
                        peer.offset = 0;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        let more = !peer.writes.is_empty();
        self.interest(id, more)
    }
    fn read(&mut self, id: Id, out: &mut Vec<Event>) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        if peer.deadline.is_some() {
            return;
        }
        for _ in 0..BATCH {
            match peer.socket.read(&mut self.scratch) {
                Ok(0) => {
                    self.disconnect(id, 1, None, out);
                    return;
                }
                Ok(n) => out.push(Event::Received(id, self.scratch[..n].to_vec())),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    self.disconnect(id, 2, Some(e), out);
                    return;
                }
            }
        }
        // mio uses edge-triggered readiness. Continue a large stream on the next poll.
        self.read_again.push(id);
    }
    fn commands(&mut self, out: &mut Vec<Event>) {
        while let Ok(cmd) = self.commands.try_recv() {
            match cmd {
                Command::Connect {
                    id,
                    host,
                    port,
                    timeout,
                } => {
                    if let Err(e) = self.connect(id, &host, port, timeout) {
                        out.push(Event::ConnectFailed(id, e));
                    }
                }
                Command::Send(id, data) => {
                    if data.is_empty() {
                        continue;
                    }
                    if let Some(peer) = self.peers.get_mut(&id) {
                        if peer.deadline.is_none() {
                            peer.writes.push_back(data);
                            if let Err(e) = self.flush(id) {
                                self.disconnect(id, 3, Some(e), out);
                            }
                        }
                    }
                }
                Command::Close(id, reason) => self.disconnect(id, reason, None, out),
            }
        }
    }
    pub fn poll(&mut self) -> io::Result<Vec<Event>> {
        let mut out = Vec::new();
        let delay = if self.read_again.is_empty() {
            Duration::from_millis(100)
        } else {
            Duration::ZERO
        };
        match self.poll.poll(&mut self.ready, Some(delay)) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(out),
            other => other?,
        }
        let again = std::mem::take(&mut self.read_again);
        self.commands(&mut out);
        let ready: Vec<_> = self
            .ready
            .iter()
            .filter(|r| r.token() != WAKE)
            .map(|r| {
                (
                    r.token().0,
                    r.is_readable() || r.is_read_closed() || r.is_error(),
                    r.is_writable() || r.is_write_closed() || r.is_error(),
                )
            })
            .collect();
        for (id, readable, writable) in ready {
            let Some(peer) = self.peers.get_mut(&id) else {
                continue;
            };
            if peer.deadline.is_some() {
                if let Some(err) = peer.socket.take_error().unwrap_or_else(Some) {
                    self.peers.remove(&id);
                    out.push(Event::ConnectFailed(id, err));
                    continue;
                }
                peer.deadline = None;
                out.push(Event::Connected(id));
            }
            if writable {
                if let Err(err) = self.flush(id) {
                    self.disconnect(id, 3, Some(err), &mut out);
                    continue;
                }
            }
            if readable && !again.contains(&id) {
                self.read(id, &mut out);
            }
        }
        for id in again {
            self.read(id, &mut out);
        }
        let now = Instant::now();
        let tick = now.duration_since(self.tick) >= Duration::from_secs(1);
        if tick {
            self.tick = now;
        }
        self.peers.retain(|&id, peer| {
            if peer.deadline.is_some_and(|end| now >= end) {
                out.push(Event::TimedOut(id));
                return false;
            }
            if tick && peer.deadline.is_none() {
                out.push(Event::Tick(id));
            }
            true
        });
        Ok(out)
    }
}
