//! Answers the window's requests over HTTP, so the interface can be developed
//! and tested in a browser: `cargo run -p numlex-shell --example serve <dir>`.

use numlex_shell::Shell;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

fn main() {
    let directory = std::env::args().nth(1).expect("pass a directory for the sheets");
    let shell = Shell::start(directory.into());
    let listener = TcpListener::bind("127.0.0.1:1421").expect("port 1421");
    for stream in listener.incoming().flatten() {
        let _ = answer(stream, &shell);
    }
}

fn answer(mut stream: TcpStream, shell: &Shell) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? <= 2 {
            break;
        }
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let reply = serde_json::from_slice(&body).map_err(|e| e.to_string()).and_then(|r| shell.call(r));
    let (status, body) = match reply {
        Ok(value) => ("200 OK", value.to_string()),
        Err(error) => ("400 Bad Request", error),
    };
    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}
