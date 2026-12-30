//! Downloads from a small server on this computer.

use super::*;
use crate::network::Adapter;
use std::net::Ipv4Addr;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

fn hash(body: &[u8]) -> [u8; 32] {
    let hash = aws_lc_rs::digest::digest(&SHA256, body);
    hash.as_ref().try_into().unwrap()
}

/// Answers one request.
async fn serve(head: &str, body: &[u8]) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let length = body.len();
    let reply = format!("HTTP/1.1 {head}\r\ncontent-length: {length}\r\n\r\n");
    let mut reply = reply.into_bytes();
    reply.extend_from_slice(body);
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = stream.read(&mut [0; 4096]).await;
        let _ = stream.write_all(&reply).await;
    });
    format!("http://127.0.0.1:{port}/x")
}

fn direct(network: watch::Receiver<Network>) -> Web {
    // A proxy set for the whole system must not see these tests.
    let client = Client::builder()
        .no_proxy()
        .redirect(redirect::Policy::custom(follow));
    let client = client.build().unwrap();
    Web { client, network }
}

async fn fetch(url: &str, hash: &[u8; 32]) -> (Result<()>, bool) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("x");
    let (_keep, network) = watch::channel(Network::Any);
    let mut web = direct(network);
    let result = web.save(url, hash, &path, &Progress::default()).await;
    (result, path.exists())
}

#[tokio::test]
async fn only_exactly_the_released_file_is_kept() {
    let good = hash(b"program");
    let url = serve("200 OK", b"program").await;
    let (result, kept) = fetch(&url, &good).await;
    result.unwrap();
    assert!(kept);
    for body in [&b"pr0gram"[..], b"progra", b"program and more", b""] {
        let url = serve("200 OK", body).await;
        let (result, kept) = fetch(&url, &good).await;
        assert_eq!(result.unwrap_err().to_string(), WRONG);
        assert!(!kept);
    }
}

#[tokio::test]
async fn errors_and_foreign_redirects_are_refused() {
    let good = hash(b"program");
    let url = serve("404 Not Found", b"program").await;
    let (result, kept) = fetch(&url, &good).await;
    assert!(result.unwrap_err().to_string().contains("404"));
    assert!(!kept);
    let target = serve("200 OK", b"program").await;
    let head = format!("302 Found\r\nlocation: {target}");
    let url = serve(&head, b"").await;
    let (result, kept) = fetch(&url, &good).await;
    assert!(result.is_err());
    assert!(!kept);
}

#[tokio::test]
async fn losing_the_network_stops_a_download() {
    let good = hash(&[7; 4000]);
    let url = serve("200 OK", &[7; 4000]).await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("x");
    let (network, seen) = watch::channel(Network::Any);
    let mut web = direct(seen);
    web.network.borrow_and_update();
    network.send(Network::Missing(None)).unwrap();
    let progress = Progress::default();
    let result = web.save(&url, &good, &path, &progress).await;
    assert!(result.unwrap_err().to_string().contains("changed"));
    assert!(!path.exists());
}

#[tokio::test]
async fn an_interrupted_or_endless_reply_is_refused() {
    let (_keep, network) = watch::channel(Network::Any);
    let url = serve("200 OK\r\ncontent-length: 9", b"half").await;
    let (result, kept) = fetch(&url, &hash(b"half")).await;
    assert!(result.is_err());
    assert!(!kept);
    let url = serve("200 OK", &vec![b'x'; MAX_TEXT + 1]).await;
    let error = direct(network).read(&url).await.unwrap_err();
    assert!(error.to_string().contains("too much"));
}

#[test]
fn only_github_over_https_is_allowed() {
    let allowed = |url| allowed(&Url::parse(url).unwrap());
    assert!(allowed("https://github.com/a"));
    assert!(allowed("https://release-assets.githubusercontent.com/a?b"));
    for bad in [
        "http://github.com/a",
        "https://github.com:8443/a",
        "https://github.com.example.org/a",
        "https://notgithubusercontent.com/a",
        "https://user@example.org/github.com",
        "https://127.0.0.1/a",
    ] {
        assert!(!allowed(bad), "{bad}");
    }
}

#[test]
fn a_missing_adapter_never_falls_back_to_another_connection() {
    assert!(client(&Network::Missing(None)).is_err());
    let adapter = Adapter {
        name: "lo".into(),
        index: 1,
        ip: Ipv4Addr::LOCALHOST.into(),
        vpn: true,
    };
    assert!(client(&Network::Only(adapter)).is_ok());
}
