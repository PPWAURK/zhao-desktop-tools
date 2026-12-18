//! Downloads a file and refuses it unless its SHA-256 matches the pinned value.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use std::time::Duration;

use crate::cancel::CancelToken;
use crate::fsx::retry_io;
use crate::runner::run_blocking;

/// How often a stalled download checks whether it was cancelled.
const POLL: Duration = Duration::from_millis(200);

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

/// Downloads `url` to `dest`. The data goes to `<dest>.part` first and is renamed only after the
/// checksum matches, so `dest` never holds a partial or tampered file.
/// `on_progress(downloaded, total)` is called for every chunk received.
pub async fn download_verified(
    client: &reqwest::Client,
    url: &str,
    expected_sha256: &str,
    dest: &Path,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| format!("Impossible de créer le dossier : {e}"))?;
    }
    let part = part_path(dest);
    let result = stream_to_part(client, url, expected_sha256, &part, cancel, &mut on_progress).await;
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    // Renaming replaces an existing file on both systems; retries cover a file held by antivirus.
    let (from, to) = (part.clone(), dest.to_path_buf());
    run_blocking(move || {
        retry_io(|| std::fs::rename(&from, &to))
            .map_err(|e| format!("Impossible d'enregistrer le fichier : {e}"))
    })
    .await
}

async fn stream_to_part(
    client: &reqwest::Client,
    url: &str,
    expected_sha256: &str,
    part: &Path,
    cancel: &CancelToken,
    on_progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let response = client.get(url).send().await.map_err(|e| format!("Connexion impossible : {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Téléchargement impossible (code {})", response.status().as_u16()));
    }
    let total = response.content_length();
    let mut file = tokio::fs::File::create(part).await.map_err(|e| format!("Impossible de créer le fichier : {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut stream = response.bytes_stream();

    loop {
        cancel.check()?;
        // Waiting in short slices keeps Cancel responsive even when the server stops sending.
        let next = match tokio::time::timeout(POLL, stream.next()).await {
            Err(_) => continue,
            Ok(next) => next,
        };
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|e| format!("Téléchargement interrompu : {e}"))?;
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|e| format!("Impossible d'écrire le fichier : {e}"))?;
        downloaded += chunk.len() as u64;
        on_progress(downloaded, total);
    }
    file.flush().await.map_err(|e| format!("Impossible d'écrire le fichier : {e}"))?;
    file.sync_all().await.map_err(|e| format!("Impossible d'écrire le fichier : {e}"))?;

    let actual = hex(&hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        return Err("Le fichier téléchargé est corrompu (somme de contrôle différente).".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serves `body` with `status` once, on a free local port; returns the URL.
    async fn serve_once(status: &'static str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            socket.write_all(head.as_bytes()).await.unwrap();
            socket.write_all(&body).await.unwrap();
        });
        format!("http://127.0.0.1:{port}/file.bin")
    }

    #[test]
    fn hashes_like_the_reference_value() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[tokio::test]
    async fn saves_the_file_when_the_checksum_matches() {
        let tmp = tempfile::tempdir().unwrap();
        let body = b"hello world".to_vec();
        let url = serve_once("200 OK", body.clone()).await;
        let dest = tmp.path().join("dl/file.bin");
        let mut last = (0, None);

        download_verified(&reqwest::Client::new(), &url, &sha256_hex(&body), &dest, &CancelToken::default(), |d, t| {
            last = (d, t)
        })
        .await
        .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert_eq!(last, (11, Some(11)));
        assert!(!part_path(&dest).exists());
    }

    #[tokio::test]
    async fn rejects_and_removes_a_file_with_the_wrong_checksum() {
        let tmp = tempfile::tempdir().unwrap();
        let url = serve_once("200 OK", b"tampered".to_vec()).await;
        let dest = tmp.path().join("file.bin");

        let err = download_verified(&reqwest::Client::new(), &url, &sha256_hex(b"original"), &dest, &CancelToken::default(), |_, _| {})
            .await
            .unwrap_err();

        assert!(err.contains("corrompu"));
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
    }

    #[tokio::test]
    async fn reports_http_errors_with_the_status_code() {
        let tmp = tempfile::tempdir().unwrap();
        let url = serve_once("404 Not Found", b"nope".to_vec()).await;

        let err = download_verified(&reqwest::Client::new(), &url, "00", &tmp.path().join("f"), &CancelToken::default(), |_, _| {})
            .await
            .unwrap_err();

        assert!(err.contains("404"));
    }

    #[tokio::test]
    async fn stops_when_cancelled_and_leaves_no_file() {
        let tmp = tempfile::tempdir().unwrap();
        let body = vec![7u8; 1000];
        let url = serve_once("200 OK", body.clone()).await;
        let cancel = CancelToken::default();
        cancel.cancel();
        let dest = tmp.path().join("f");

        let err = download_verified(&reqwest::Client::new(), &url, &sha256_hex(&body), &dest, &cancel, |_, _| {})
            .await
            .unwrap_err();

        assert_eq!(err, crate::cancel::CANCELLED);
        assert!(!dest.exists() && !part_path(&dest).exists());
    }

    #[tokio::test]
    async fn replaces_an_older_file_at_the_destination() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("f");
        std::fs::write(&dest, b"old").unwrap();
        let url = serve_once("200 OK", b"new".to_vec()).await;

        download_verified(&reqwest::Client::new(), &url, &sha256_hex(b"new"), &dest, &CancelToken::default(), |_, _| {})
            .await
            .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
    }
}

#[cfg(test)]
mod stalled_server_tests {
    use super::*;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Sends the headers of a 100-byte file, then goes silent.
    async fn serve_then_stall() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        format!("http://127.0.0.1:{port}/file.bin")
    }

    #[tokio::test]
    async fn cancel_is_honoured_while_the_server_is_silent() {
        let tmp = tempfile::tempdir().unwrap();
        let url = serve_then_stall().await;
        let cancel = CancelToken::default();
        let stopper = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            stopper.cancel();
        });
        let started = Instant::now();

        let err = download_verified(&reqwest::Client::new(), &url, "00", &tmp.path().join("f"), &cancel, |_, _| {})
            .await
            .unwrap_err();

        assert_eq!(err, crate::cancel::CANCELLED);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_silent_server_is_given_up_on_after_the_read_timeout() {
        let tmp = tempfile::tempdir().unwrap();
        let url = serve_then_stall().await;
        let client = reqwest::Client::builder().read_timeout(Duration::from_millis(300)).build().unwrap();
        let started = Instant::now();

        let err = download_verified(&client, &url, "00", &tmp.path().join("f"), &CancelToken::default(), |_, _| {})
            .await
            .unwrap_err();

        assert!(err.contains("interrompu"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
