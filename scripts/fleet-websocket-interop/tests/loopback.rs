use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::SinkExt;
use futures_util::StreamExt;
use h12tiny_web::WebSocketClientHandshake;
use h12tiny_web::WebSocketFrame;
use h12tiny_web::WebSocketOpCode;
use h12tiny_web::WebSocketPayload;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{CloseCode, Data, OpCode};
use tokio_util::compat::TokioAsyncReadCompatExt;

const INIT: &str = r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"fleet-probe","version":"0"}}}"#;
const INITIALIZED: &str = r#"{"method":"initialized"}"#;
const REPLY: &str = r#"{"id":1,"result":{"userAgent":"fixture-é"}}"#;
const PING: &[u8] = b"fleet-keepalive";
const CLOSE_REASON: &str = "completed";

#[derive(Debug, PartialEq, Eq)]
struct Transcript {
    text: Vec<u8>,
    binary: Vec<u8>,
    close: Vec<u8>,
}

fn fixture_batch() -> Vec<u8> {
    (0..64 * 1024).map(|i| (i % 251) as u8).collect()
}

// The same checkout-pinned Tungstenite server drives both clients.
async fn serve(listener: TcpListener) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut peer = accept_async(stream).await.unwrap();
    assert_eq!(
        peer.next().await.unwrap().unwrap().into_text().unwrap(),
        INIT
    );
    let split = REPLY.find('é').unwrap() + 1;
    let (first, last) = REPLY.as_bytes().split_at(split);
    peer.send(Message::Frame(Frame::message(
        first.to_vec(),
        OpCode::Data(Data::Text),
        false,
    )))
    .await
    .unwrap();
    peer.send(Message::Ping(PING.into())).await.unwrap();
    peer.send(Message::Frame(Frame::message(
        last.to_vec(),
        OpCode::Data(Data::Continue),
        true,
    )))
    .await
    .unwrap();
    let mut pong = false;
    let mut initialized = false;
    while !pong || !initialized {
        match peer.next().await.unwrap().unwrap() {
            Message::Pong(bytes) => {
                assert_eq!(bytes.as_ref(), PING);
                assert!(!pong);
                pong = true;
            }
            Message::Text(text) => {
                assert_eq!(text, INITIALIZED);
                assert!(!initialized);
                initialized = true;
            }
            frame => panic!("unexpected frame: {frame:?}"),
        }
    }
    peer.send(Message::Binary(fixture_batch().into()))
        .await
        .unwrap();
    peer.send(Message::Close(Some(CloseFrame {
        code: CloseCode::Normal,
        reason: CLOSE_REASON.into(),
    })))
    .await
    .unwrap();
    let Message::Close(Some(close)) = peer.next().await.unwrap().unwrap() else {
        panic!("peer did not complete close");
    };
    assert_eq!(close.code, CloseCode::Normal);
    assert_eq!(close.reason, CLOSE_REASON);
}

async fn baseline(addr: SocketAddr) -> Transcript {
    let (mut ws, _) = connect_async(format!("ws://{addr}/")).await.unwrap();
    ws.send(Message::Text(INIT.into())).await.unwrap();
    let text = loop {
        match ws.next().await.unwrap().unwrap() {
            Message::Ping(_) => ws.flush().await.unwrap(),
            Message::Text(text) => break text.as_bytes().to_vec(),
            frame => panic!("unexpected frame: {frame:?}"),
        }
    };
    ws.send(Message::Text(INITIALIZED.into())).await.unwrap();
    let Message::Binary(binary) = ws.next().await.unwrap().unwrap() else {
        panic!("expected binary batch");
    };
    let Message::Close(Some(close)) = ws.next().await.unwrap().unwrap() else {
        panic!("expected normal close");
    };
    ws.flush().await.unwrap();
    let mut close_payload = u16::from(close.code).to_be_bytes().to_vec();
    close_payload.extend_from_slice(close.reason.as_bytes());
    Transcript {
        text,
        binary: binary.to_vec(),
        close: close_payload,
    }
}

async fn fleet(addr: SocketAddr) -> Transcript {
    let stream = TcpStream::connect(addr).await.unwrap();
    let (connection, response) = WebSocketClientHandshake::new(addr.to_string(), "/")
        .prepare()
        .unwrap()
        .connect(stream.compat())
        .await
        .unwrap();
    assert!(response.subprotocol().is_none());
    assert!(response.extensions().is_empty());
    let (mut reader, writer) = connection.split();
    let writer = Arc::new(Mutex::new(writer));
    writer
        .lock()
        .await
        .write_frame(WebSocketFrame::text(WebSocketPayload::Borrowed(
            INIT.as_bytes(),
        )))
        .await
        .unwrap();
    let mut auto_reply = |frame| {
        let writer = Arc::clone(&writer);
        async move {
            let mut writer = writer.lock().await;
            writer.write_frame(frame).await?;
            writer.flush().await
        }
    };
    let frame = reader.read_frame(&mut auto_reply).await.unwrap();
    assert_eq!(frame.opcode, WebSocketOpCode::Text);
    let text = frame.payload.to_vec();
    writer
        .lock()
        .await
        .write_frame(WebSocketFrame::text(WebSocketPayload::Borrowed(
            INITIALIZED.as_bytes(),
        )))
        .await
        .unwrap();
    let frame = reader.read_frame(&mut auto_reply).await.unwrap();
    assert_eq!(frame.opcode, WebSocketOpCode::Binary);
    let binary = frame.payload.to_vec();
    let frame = reader.read_frame(&mut auto_reply).await.unwrap();
    assert_eq!(frame.opcode, WebSocketOpCode::Close);
    Transcript {
        text,
        binary,
        close: frame.payload.to_vec(),
    }
}

#[tokio::test]
async fn fleet_protocol_matches_codex_for_plain_loopback() {
    let expected = tokio::time::timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let (transcript, ()) = tokio::join!(baseline(addr), serve(listener));
        transcript
    })
    .await
    .expect("Codex baseline loopback timed out");
    let actual = tokio::time::timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let (transcript, ()) = tokio::join!(fleet(addr), serve(listener));
        transcript
    })
    .await
    .expect("fleet candidate loopback timed out");
    assert_eq!(expected.text, REPLY.as_bytes());
    assert_eq!(expected.binary, fixture_batch());
    assert_eq!(
        expected.close,
        [&1000_u16.to_be_bytes()[..], CLOSE_REASON.as_bytes()].concat()
    );
    assert_eq!(actual, expected);
}
