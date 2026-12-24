//! aca-client against tiny servers inside the test on 127.0.0.1.
use aca_client::{Client, Event, NO_ANSWER};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

/// A server answering as the app's would: JSON, an error status with its message, plain "Not found", bytes.
fn serve() -> String {
    let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = srv.server_addr().to_ip().unwrap().port();
    thread::spawn(move || {
        for mut rq in srv.incoming_requests() {
            let url = rq.url().to_string();
            let method = rq.method().to_string();
            let ctype = rq.headers().iter().find(|h| h.field.equiv("Content-Type")).map(|h| h.value.to_string());
            let mut body = Vec::new();
            rq.as_reader().read_to_end(&mut body).unwrap();
            let json_h = || tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            let j = |code: u16, v: Value| tiny_http::Response::from_string(v.to_string()).with_status_code(code).with_header(json_h());
            let resp = match (method.as_str(), url.as_str()) {
                ("GET", "/api/settings") => j(200, json!({ "lang": "ar", "port": 5050, "name": "كنيسة" })),
                ("POST", "/api/settings") | ("POST", "/api/update/check") => j(200, json!({
                    "method": method, "ctype": ctype, "len": body.len(),
                    "got": serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null),
                })),
                ("POST", "/api/english/keys") => j(400, json!({ "ok": false, "error": "That key was refused" })),
                ("GET", "/images/%D8%B5%20b.png") => tiny_http::Response::from_data(vec![0u8, 1, 2, 255]),
                ("POST", "/api/upload") => j(200, json!({ "len": body.len(), "ctype": ctype, "last": body.last() })),
                ("GET", "/boom") => tiny_http::Response::from_string("<html>boom</html>").with_status_code(500),
                ("GET", "/empty") => tiny_http::Response::from_data(Vec::new()),
                ("GET", "/words") => tiny_http::Response::from_string("just words"),
                _ => tiny_http::Response::from_string("Not found").with_status_code(404),
            };
            let _ = rq.respond(resp);
        }
    });
    format!("http://127.0.0.1:{port}/")
}

#[test]
fn json_both_ways() {
    let c = Client::new(&serve());
    assert!(c.base().starts_with("http://127.0.0.1:") && !c.base().ends_with('/'));
    let s = c.get("/api/settings").unwrap();
    assert_eq!(s["lang"], "ar");
    assert_eq!(s["name"], "كنيسة");
    let r = c.post("/api/settings", &json!({ "fontSize": 54, "lang": "ar" })).unwrap();
    assert_eq!(r["method"], "POST");
    assert_eq!(r["ctype"], "application/json");
    assert_eq!(r["got"], json!({ "fontSize": 54, "lang": "ar" }));
    // fetch(url, { method: 'POST' }): no body, no type
    let r = c.post("/api/update/check", &Value::Null).unwrap();
    assert_eq!(r["len"], 0);
    assert_eq!(r["ctype"], Value::Null);
    // a clone shares the connections and the base
    let c2 = c.clone();
    assert_eq!(c2.get("/api/settings").unwrap()["port"], 5050);
    assert_eq!(c.get("/empty").unwrap(), Value::Null);
    assert_eq!(c.get("/words").unwrap(), json!("just words"));
}

#[test]
fn errors_are_the_messages_the_pages_showed() {
    let c = Client::new(&serve());
    assert_eq!(c.post("/api/english/keys", &json!({ "esv": "x" })).unwrap_err(), "That key was refused");
    assert_eq!(c.get("/api/videos").unwrap_err(), "HTTP 404");
    assert_eq!(c.get("/boom").unwrap_err(), "HTTP 500");
    assert_eq!(c.get_bytes("/nothing.png").unwrap_err(), "HTTP 404");
    // nothing listening
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let gone = Client::new(&format!("http://127.0.0.1:{port}"));
    assert_eq!(gone.get("/api/settings").unwrap_err(), NO_ANSWER);
    assert_eq!(gone.post("/api/settings", &json!({})).unwrap_err(), NO_ANSWER);
}

#[test]
fn bytes_both_ways() {
    let c = Client::new(&serve());
    // a name with a space and Arabic in it is %-encoded on the way
    assert_eq!(c.get_bytes("/images/ص b.png").unwrap(), vec![0u8, 1, 2, 255]);
    let r = c.post_bytes("/api/upload", "image/png", vec![9u8; 70_000]).unwrap();
    assert_eq!(r["len"], 70_000);
    assert_eq!(r["ctype"], "image/png");
    assert_eq!(r["last"], 9);
}

fn read_head(s: &mut std::net::TcpStream) -> String {
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).unwrap() == 0 {
            break;
        }
        head.push(b[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

#[test]
fn the_event_stream_picks_up_a_dropped_connection() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let head = read_head(&mut s);
        assert!(head.starts_with("GET /api/events HTTP/1.1\r\n"), "{head}");
        assert!(head.contains("Accept: text/event-stream"));
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        let body = "retry: 50\n\nevent: settings\ndata: {\"lang\":\"ar\",\"church\":\"كنيسة\"}\n\n: ping\n\n\
                    event: notice\ndata: {\"a\":\ndata: 1}\n\ndata: plain words\n\nid: 7\nevent: level\ndata: 0.5\n\n\
                    event: half\ndata: never";
        // chunks cut anywhere, even inside a line or a letter
        for piece in body.as_bytes().chunks(7) {
            s.write_all(format!("{:x}\r\n", piece.len()).as_bytes()).unwrap();
            s.write_all(piece).unwrap();
            s.write_all(b"\r\n").unwrap();
            s.flush().unwrap();
        }
        drop(s); // dropped in the middle of an event
        let (mut s, _) = l.accept().unwrap();
        let head = read_head(&mut s);
        assert!(head.contains("Last-Event-ID: 7"), "{head}");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: screen\r\ndata: {\"kind\":\"verse\"}\r\n\r\n")
            .unwrap();
        s.flush().unwrap();
        thread::sleep(Duration::from_millis(500));
    });
    let rx = Client::new(&format!("http://127.0.0.1:{port}")).events();
    let mut got: Vec<Event> = Vec::new();
    while got.len() < 8 {
        got.push(rx.recv_timeout(Duration::from_secs(10)).expect("an event"));
    }
    let want = [
        ("open", Value::Null),
        ("settings", json!({ "lang": "ar", "church": "كنيسة" })),
        ("notice", json!({ "a": 1 })),
        ("message", json!("plain words")),
        ("level", json!(0.5)),
        ("error", Value::Null),
        ("open", Value::Null),
        ("screen", json!({ "kind": "verse" })),
    ];
    let got: Vec<(String, Value)> = got.into_iter().map(|e| (e.name, e.data)).collect();
    let want: Vec<(String, Value)> = want.into_iter().map(|(n, d)| (n.to_string(), d)).collect();
    assert_eq!(got, want);
    srv.join().unwrap();
}

#[test]
fn the_event_stream_keeps_trying_while_nothing_answers() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let rx = Client::new(&format!("http://127.0.0.1:{port}")).events();
    let e = rx.recv_timeout(Duration::from_secs(10)).expect("an error event");
    assert_eq!(e.name, "error");
    // the server comes up on that port: the stream opens by itself
    let l = TcpListener::bind(("127.0.0.1", port)).unwrap();
    thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        read_head(&mut s);
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: hold\ndata: {\"on\":true}\n\n").unwrap();
        thread::sleep(Duration::from_secs(2));
    });
    let mut names = Vec::new();
    while !names.iter().any(|n| n == "hold") {
        let e = rx.recv_timeout(Duration::from_secs(10)).expect("events after the server came up");
        names.push(e.name);
    }
    assert!(names.contains(&"open".to_string()));
}
