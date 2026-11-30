use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket},
    thread,
    time::{Duration, Instant},
};

pub(super) fn run() {
    let mut arguments = std::env::args().skip(2);
    let port: u16 = arguments.next().expect("OSCQuery fixture port").parse().unwrap();
    let journal = arguments.next().expect("OSCQuery fixture journal");
    let mut journal = OpenOptions::new().create_new(true).write(true).open(journal).unwrap();
    // The owned process is running before its OSCQuery endpoint becomes reachable.
    thread::sleep(Duration::from_millis(800));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let osc_port = udp.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    udp.set_nonblocking(true).unwrap();
    record(&mut journal, json!({"pid": std::process::id()})).unwrap();

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut packet = [0u8; 4096];
    while Instant::now() < deadline {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = respond(&mut stream, osc_port);
        }
        while let Ok((length, _)) = udp.recv_from(&mut packet) {
            if let Some(event) = decode(&packet[..length]) {
                record(&mut journal, event).unwrap();
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn record(journal: &mut impl Write, event: Value) -> io::Result<()> {
    writeln!(journal, "{event}")?;
    journal.flush()
}

fn respond(stream: &mut TcpStream, osc_port: u16) -> io::Result<()> {
    let timeout = Some(Duration::from_millis(250));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut reader = BufReader::new(&*stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let body = match line.split_whitespace().nth(1) {
        Some("/?HOST_INFO") => json!({"NAME": "Managed OSCQuery Fixture", "OSC_PORT": osc_port}),
        Some("/") => json!({
            "CONTENTS": {
                "AppControl": {"CONTENTS": {
                    "currentState": {"TYPE": "s", "ACCESS": 2},
                    "reloadState": {"TYPE": "I", "ACCESS": 2}
                }},
                "fire": {"TYPE": "I", "ACCESS": 2}
            }
        }),
        _ => json!({}),
    };
    for _ in 0..32 {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
    }
    let body = body.to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn string(packet: &[u8]) -> Option<(&str, &[u8])> {
    let end = packet.iter().position(|&byte| byte == 0)?;
    Some((std::str::from_utf8(&packet[..end]).ok()?, packet.get((end + 4) & !3..)?))
}

fn decode(packet: &[u8]) -> Option<Value> {
    let (address, packet) = string(packet)?;
    let (tag, packet) = string(packet)?;
    match tag {
        ",s" => Some(json!({"address": address, "value": string(packet)?.0})),
        ",I" => Some(json!({"address": address})),
        _ => None,
    }
}
