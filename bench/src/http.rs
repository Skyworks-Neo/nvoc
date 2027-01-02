//! Two fixed POST endpoints. Plain HTTP is reserved for local testing.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;

use crate::proto::{Challenge, Receipt, Submission, encode_submission_bytes};

pub const DEFAULT_HUB: &str = "https://bench.skyw.top";
const MAX_RESPONSE: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

pub fn fetch_challenge(hub: &str) -> Result<Challenge> {
    post(hub, "/api/v1/challenge", b"{}")
}

pub fn submit(hub: &str, submission: &Submission) -> Result<Receipt> {
    post(
        hub,
        "/api/v1/submissions",
        &encode_submission_bytes(submission)?,
    )
}

fn post<T: DeserializeOwned>(hub: &str, endpoint: &str, body: &[u8]) -> Result<T> {
    let hub = hub.trim_end_matches('/');
    ensure!(
        !hub.contains(['?', '#', '@', '\\'])
            && !hub.chars().any(|c| c.is_control() || c.is_whitespace()),
        "invalid hub URL"
    );
    let response = if let Some(rest) = hub.strip_prefix("http://") {
        let (authority, base) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        local_post(authority, &format!("{base}{endpoint}"), body)?
    } else if let Some(rest) = hub.strip_prefix("https://") {
        ensure!(
            !rest.is_empty() && !rest.starts_with('/'),
            "missing HTTPS host"
        );
        https_post(&format!("{hub}{endpoint}"), body)?
    } else {
        bail!("expected an https:// hub or a loopback http:// hub")
    };
    serde_json::from_slice(&response).with_context(|| format!("invalid response from {endpoint}"))
}

fn https_post(url: &str, body: &[u8]) -> Result<Vec<u8>> {
    const MAX_STDERR: usize = 4096;
    const STATUS_RESERVE: usize = 32;
    let curl = if cfg!(windows) { "curl.exe" } else { "curl" };
    // Avoid --fail-with-body and --max-filesize so older Windows 10 curl
    // builds work and chunked responses stay bounded.
    let mut child = Command::new(curl)
        .args([
            "-q",
            "--globoff",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--silent",
            "--show-error",
            "--max-time",
            "20",
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "--write-out",
            "\n%{http_code}",
            "--url",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("HTTPS submissions require system curl")?;
    let sent = {
        let mut stdin = child.stdin.take().context("opening curl stdin")?;
        stdin.write_all(body)
    };
    let mut stderr_pipe = child.stderr.take().context("opening curl stderr")?;
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe
            .by_ref()
            .take(MAX_STDERR as u64)
            .read_to_end(&mut buf);
        buf
    });
    let mut stdout = Vec::new();
    let stdout_pipe = child.stdout.take().context("opening curl stdout")?;
    let read_res = stdout_pipe
        .take((MAX_RESPONSE + STATUS_RESERVE + 1) as u64)
        .read_to_end(&mut stdout);
    let status = child.wait()?;
    let stderr = stderr_handle.join().unwrap_or_default();
    if !status.success() {
        bail!(
            "hub request failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        );
    }
    sent?;
    read_res?;
    ensure!(
        stdout.len() <= MAX_RESPONSE + STATUS_RESERVE,
        "oversized hub response"
    );
    let split = stdout
        .iter()
        .rposition(|&b| b == b'\n')
        .context("missing HTTP status from curl")?;
    let http_status: u16 = std::str::from_utf8(&stdout[split + 1..])
        .context("invalid HTTP status from curl")?
        .trim()
        .parse()
        .context("invalid HTTP status code from curl")?;
    let payload = &stdout[..split];
    ensure!(payload.len() <= MAX_RESPONSE, "oversized hub response");
    ensure!(
        (200..300).contains(&http_status),
        "HTTP {http_status}: {}",
        String::from_utf8_lossy(&payload[..payload.len().min(512)]).trim()
    );
    Ok(payload.to_vec())
}

fn loopback(authority: &str) -> Result<(&str, u16)> {
    for host in ["127.0.0.1", "localhost", "[::1]"] {
        if let Some(suffix) = authority.strip_prefix(host) {
            let port = if suffix.is_empty() {
                80
            } else {
                suffix
                    .strip_prefix(':')
                    .context("HTTP requires a loopback host")?
                    .parse()?
            };
            return Ok((host.trim_matches(['[', ']']), port));
        }
    }
    bail!("plaintext HTTP is only allowed for 127.0.0.1, localhost or [::1]")
}

fn local_post(authority: &str, path: &str, body: &[u8]) -> Result<Vec<u8>> {
    let mut stream = loopback(authority)?
        .to_socket_addrs()?
        .filter(|addr| addr.ip().is_loopback())
        .find_map(|addr| TcpStream::connect_timeout(&addr, TIMEOUT).ok())
        .context("cannot connect to loopback hub")?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    read_response(stream)
}

fn line(reader: &mut impl BufRead) -> Result<String> {
    let mut text = String::new();
    reader.read_line(&mut text)?;
    ensure!(text.ends_with("\r\n"), "truncated HTTP response");
    text.truncate(text.len() - 2);
    Ok(text)
}

fn read_response(stream: impl Read) -> Result<Vec<u8>> {
    let mut reader = BufReader::new(stream.take(MAX_RESPONSE as u64 + 1));
    let status: u16 = line(&mut reader)?
        .split_whitespace()
        .nth(1)
        .context("missing HTTP status")?
        .parse()?;
    let mut length = None;
    let mut chunked = false;
    loop {
        let header = line(&mut reader)?;
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').context("invalid HTTP header")?;
        if name.eq_ignore_ascii_case("Content-Length") {
            ensure!(length.is_none(), "duplicate Content-Length");
            length = Some(value.trim().parse::<usize>()?);
        } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
            ensure!(
                value.trim().eq_ignore_ascii_case("chunked"),
                "unsupported HTTP encoding"
            );
            chunked = true;
        }
    }
    let mut body = Vec::new();
    if chunked {
        ensure!(length.is_none(), "ambiguous HTTP framing");
        loop {
            let header = line(&mut reader)?;
            let size = usize::from_str_radix(header.split(';').next().unwrap_or("").trim(), 16)?;
            if size == 0 {
                while !line(&mut reader)?.is_empty() {}
                break;
            }
            ensure!(size <= MAX_RESPONSE - body.len(), "oversized chunk");
            let start = body.len();
            body.resize(start + size, 0);
            reader.read_exact(&mut body[start..])?;
            ensure!(line(&mut reader)?.is_empty(), "invalid chunk terminator");
        }
    } else if let Some(length) = length {
        ensure!(length <= MAX_RESPONSE, "oversized response");
        body.resize(length, 0);
        reader.read_exact(&mut body)?;
    } else {
        reader.read_to_end(&mut body)?;
    }
    ensure!(reader.get_ref().limit() > 0, "oversized HTTP response");
    ensure!(
        (200..300).contains(&status),
        "HTTP {status}: {}",
        String::from_utf8_lossy(&body)
    );
    Ok(body)
}

/// Validate locally before contacting the hub. Never reuse a saved proof.
pub fn upload(hub: &str, payload: &crate::proto::Payload) -> Result<Receipt> {
    use crate::proto::{
        compute_canary, fingerprint_hex, solve_pow, validate_challenge, validate_payload,
    };
    validate_payload(payload)?;
    ensure!(
        payload.bench.as_ref().is_none_or(|b| b.sdc_errors == 0),
        "GEMM integrity failure"
    );
    let challenge = fetch_challenge(hub)?;
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    validate_challenge(&challenge, now_unix)?;
    let canary_digest = compute_canary(&challenge.seed_hex, &payload.gpu.pci_id)?;
    let pow_nonce = solve_pow(&challenge, &fingerprint_hex(payload))?;
    submit(
        hub,
        &Submission {
            payload: payload.clone(),
            challenge: challenge.challenge,
            pow_nonce,
            canary_digest,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{Client, GPU, Payload, SCHEMA, Unlock, fingerprint_hex};
    use sha2::{Digest, Sha256};
    use std::net::TcpListener;

    #[test]
    fn restrict_http_to_loopback() {
        for addr in ["127.0.0.1", "localhost:8080", "[::1]:5000"] {
            assert!(loopback(addr).is_ok());
        }
        for addr in [
            "example.org",
            "127.0.0.1.example",
            "localhost@evil",
            "[::1]foo",
            "localhost:65536",
            "127.0.0.2",
        ] {
            assert!(loopback(addr).is_err());
        }
        for url in [
            "file:///tmp/data",
            "http://localhost/\r\nX-Test: x",
            "https://user@example.com",
        ] {
            assert!(fetch_challenge(url).is_err());
        }
    }

    #[test]
    fn eof_framing_and_malformed_responses() {
        assert_eq!(
            read_response(&b"HTTP/1.0 200 OK\r\n\r\nabc"[..]).unwrap(),
            b"abc"
        );
        for response in [
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc",
            "HTTP/1.1 200 OK\r\nContent-Length: 65537\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nabc",
            "HTTP/1.1 403 Forbidden\r\n\r\n{}",
        ] {
            assert!(read_response(response.as_bytes()).is_err());
        }
    }

    fn request(listener: &TcpListener, path: &str) -> (TcpStream, Vec<u8>) {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut reader = BufReader::new(&mut stream);
        assert_eq!(
            line(&mut reader).unwrap(),
            format!("POST /api/v1/{path} HTTP/1.1")
        );
        let mut length = None;
        loop {
            let h = line(&mut reader).unwrap();
            if h.is_empty() {
                break;
            }
            if let Some(value) = h.strip_prefix("Content-Length: ") {
                length = Some(value.parse::<usize>().unwrap());
            }
        }
        let mut body = vec![0; length.unwrap()];
        reader.read_exact(&mut body).unwrap();
        (stream, body)
    }

    #[test]
    fn loopback_challenge_proof_and_receipt() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let hub = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut first, body) = request(&listener, "challenge");
            assert_eq!(body, b"{}");
            let seed = "000102030405060708090a0b0c0d0e0f";
            let challenge = format!(
                r#"{{"challenge":"abc","seed_hex":"{seed}","difficulty":9,"expires_at":2100000000}}"#
            );
            // Keep this socket open until the second request to catch read-to-EOF hangs.
            write!(
                first,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{challenge}",
                challenge.len()
            )
            .unwrap();
            let (mut second, body) = request(&listener, "submissions");
            assert!(body.len() <= 2048);
            let sub: Submission = serde_json::from_slice(&body).unwrap();
            assert_eq!(sub.challenge, "abc");
            assert_eq!(sub.canary_digest, "b6d934683c8e2248");
            let hash = Sha256::digest(format!(
                "abc:{}:{}",
                fingerprint_hex(&sub.payload),
                sub.pow_nonce
            ));
            assert!(hash[0] == 0 && hash[1] < 128);
            write!(
                second,
                "HTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\n\r\n"
            )
            .unwrap();
            for chunk in [
                r#"{"id":"42","#,
                r#""url":"/r/42","tier":"verified_physics","deduped":false}"#,
            ] {
                write!(second, "{:x};ext=1\r\n{chunk}\r\n", chunk.len()).unwrap();
            }
            write!(second, "0\r\nX-Trailer: ok\r\n\r\n").unwrap();
        });
        let payload = Payload {
            schema: SCHEMA.into(),
            gpu: GPU {
                pci_id: "10de:2216".into(),
                ..GPU::default()
            },
            client: Client {
                tool: "nvbench".into(),
                ..Client::default()
            },
            unlock: Unlock {
                status: "unknown".into(),
                ..Unlock::default()
            },
            ..Payload::default()
        };
        let receipt = upload(&hub, &payload).unwrap();
        assert_eq!(receipt.url, "/r/42");
        server.join().unwrap();
    }
}
