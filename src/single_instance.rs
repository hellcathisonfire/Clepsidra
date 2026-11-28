//! One Clepsidra at a time. The first instance listens on a loopback port;
//! later launches (e.g. clicking a magnet link) hand their arguments over and exit.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

const PORT: u16 = 47_613;
const MAGIC: &str = "CLEPSIDRA/1";

pub enum Role {
    Primary(TcpListener),
    /// Another instance took our arguments.
    Forwarded,
}

pub fn acquire(args: &[String]) -> Role {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    match TcpListener::bind(addr) {
        Ok(l) => Role::Primary(l),
        Err(_) => {
            if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
                let mut msg = format!("{MAGIC}\n");
                if args.is_empty() {
                    msg.push_str("--show\n");
                }
                for a in args {
                    msg.push_str(&a.replace('\n', " "));
                    msg.push('\n');
                }
                if s.write_all(msg.as_bytes()).is_ok() {
                    return Role::Forwarded;
                }
            }
            // Port taken by something else: run anyway, without forwarding.
            match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))) {
                Ok(l) => Role::Primary(l),
                Err(_) => Role::Forwarded,
            }
        }
    }
}

/// Accept forwarded argument lists on a background thread.
pub fn serve(listener: TcpListener, on_args: impl Fn(Vec<String>) + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let mut lines = BufReader::new(stream).lines();
            if lines.next().and_then(Result::ok).as_deref() != Some(MAGIC) {
                continue;
            }
            let args: Vec<String> = lines.map_while(Result::ok).filter(|l| !l.is_empty()).collect();
            on_args(args);
        }
    });
}
