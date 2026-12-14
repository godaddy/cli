use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

/// Serves one response made of `head` then, after `pause`, `tail`, and keeps the
/// connection open for `hold` before closing it.
async fn serve(head: String, tail: Vec<u8>, pause: Duration, hold: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let (head, tail) = (head.clone(), tail.clone());
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 8192];
                let _ = socket.read(&mut buffer).await;
                let _ = socket.write_all(head.as_bytes()).await;
                tokio::time::sleep(pause).await;
                let _ = socket.write_all(&tail).await;
                tokio::time::sleep(hold).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    format!("http://{address}")
}

async fn fetch(url: &str) -> Response {
    reqwest::get(url).await.expect("headers arrive")
}

#[tokio::test]
async fn a_short_body_is_read_whole() {
    let url = serve(
        "HTTP/1.1 500 X\r\ncontent-length: 5\r\n\r\n".to_owned(),
        b"hello".to_vec(),
        Duration::ZERO,
        Duration::ZERO,
    )
    .await;

    let body = diagnostic_body(fetch(&url).await, 1024, Duration::from_secs(5)).await;

    assert_eq!(body, b"hello");
}

/// A body longer than the limit is cut at it, and says so.
#[tokio::test]
async fn a_long_body_is_cut_at_the_limit() {
    let url = serve(
        "HTTP/1.1 500 X\r\ncontent-length: 5000\r\n\r\n".to_owned(),
        vec![b'x'; 5000],
        Duration::ZERO,
        Duration::ZERO,
    )
    .await;

    let body = diagnostic_body(fetch(&url).await, 100, Duration::from_secs(5)).await;

    assert!(body.starts_with(&[b'x'; 100]));
    assert!(body.ends_with(b"<response body incomplete>"));
    assert!(body.len() < 200, "{}", body.len());
}

/// A body that stalls is given up on at the timeout, with what had arrived.
#[tokio::test]
async fn a_stalled_body_is_given_up_on() {
    let url = serve(
        "HTTP/1.1 500 X\r\ncontent-length: 1000\r\n\r\npartial".to_owned(),
        Vec::new(),
        Duration::ZERO,
        Duration::from_secs(30),
    )
    .await;
    let started = std::time::Instant::now();

    let body = diagnostic_body(fetch(&url).await, 1024, Duration::from_millis(200)).await;

    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(body.starts_with(b"partial"));
    assert!(body.ends_with(b"<response body incomplete>"));
}

/// A body that is cut off is shown with what arrived and a note, not lost.
#[tokio::test]
async fn a_body_that_is_cut_off_is_shown_with_what_arrived() {
    let url = serve(
        "HTTP/1.1 500 X\r\ncontent-length: 1000\r\n\r\npartial".to_owned(),
        Vec::new(),
        Duration::ZERO,
        Duration::ZERO,
    )
    .await;

    let body = diagnostic_body(fetch(&url).await, 1024, Duration::from_secs(5)).await;

    assert!(body.starts_with(b"partial"));
    assert!(body.ends_with(b"<response body incomplete>"));
}
