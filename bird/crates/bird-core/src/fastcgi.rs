use anyhow::{Context, Result, anyhow};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const FCGI_VERSION_1: u8 = 1;
const FCGI_BEGIN_REQUEST: u8 = 1;
const FCGI_END_REQUEST: u8 = 3;
const FCGI_PARAMS: u8 = 4;
const FCGI_STDIN: u8 = 5;
const FCGI_STDOUT: u8 = 6;
const FCGI_STDERR: u8 = 7;
const FCGI_RESPONDER: u16 = 1;
const FCGI_MAX_CHUNK: usize = 65500;

#[derive(Debug, Clone)]
pub struct FastCgiResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub stderr: String,
}

pub async fn execute_fastcgi(
    addr: SocketAddr,
    params: &BTreeMap<String, String>,
    stdin_body: &[u8],
    timeout: Duration,
) -> Result<FastCgiResponse> {
    tokio::time::timeout(timeout, execute_fastcgi_inner(addr, params, stdin_body))
        .await
        .map_err(|_| anyhow!("PHP-CGI timeout sau {}s tại {addr}", timeout.as_secs()))?
}

async fn execute_fastcgi_inner(
    addr: SocketAddr,
    params: &BTreeMap<String, String>,
    stdin_body: &[u8],
) -> Result<FastCgiResponse> {
    let mut stream = TcpStream::connect(addr)
        .await
        .with_context(|| format!("Không kết nối được PHP-CGI worker tại {addr}"))?;
    let _ = stream.set_nodelay(true);

    let request_id: u16 = 1;

    let mut begin_body = [0u8; 8];
    begin_body[0..2].copy_from_slice(&FCGI_RESPONDER.to_be_bytes());
    begin_body[2] = 0; // Do not keep connection open
    write_record(&mut stream, FCGI_BEGIN_REQUEST, request_id, &begin_body).await?;

    let encoded_params = encode_params(params);
    for chunk in encoded_params.chunks(FCGI_MAX_CHUNK) {
        write_record(&mut stream, FCGI_PARAMS, request_id, chunk).await?;
    }
    write_record(&mut stream, FCGI_PARAMS, request_id, &[]).await?;

    for chunk in stdin_body.chunks(FCGI_MAX_CHUNK) {
        write_record(&mut stream, FCGI_STDIN, request_id, chunk).await?;
    }
    write_record(&mut stream, FCGI_STDIN, request_id, &[]).await?;
    stream.flush().await?;

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();

    loop {
        let mut header = [0u8; 8];
        if let Err(err) = stream.read_exact(&mut header).await {
            if err.kind() == std::io::ErrorKind::UnexpectedEof && !stdout_buf.is_empty() {
                break;
            }
            return Err(err).context("Lỗi đọc FastCGI record header từ PHP-CGI");
        }

        let record_type = header[1];
        let content_len = u16::from_be_bytes([header[4], header[5]]) as usize;
        let padding_len = header[6] as usize;

        let mut payload = vec![0u8; content_len];
        if content_len > 0 {
            stream.read_exact(&mut payload).await?;
        }
        if padding_len > 0 {
            let mut pad = vec![0u8; padding_len];
            stream.read_exact(&mut pad).await?;
        }

        match record_type {
            FCGI_STDOUT => stdout_buf.extend_from_slice(&payload),
            FCGI_STDERR => stderr_buf.extend_from_slice(&payload),
            FCGI_END_REQUEST => break,
            _ => {}
        }
    }

    let stderr = String::from_utf8_lossy(&stderr_buf).trim().to_string();
    let (status, headers, body) = parse_cgi_output(&stdout_buf);

    Ok(FastCgiResponse {
        status,
        headers,
        body,
        stderr,
    })
}

async fn write_record(
    stream: &mut TcpStream,
    record_type: u8,
    request_id: u16,
    content: &[u8],
) -> Result<()> {
    let content_len = content.len();
    let padding_len = (8 - (content_len % 8)) % 8;
    let mut header = [0u8; 8];
    header[0] = FCGI_VERSION_1;
    header[1] = record_type;
    header[2..4].copy_from_slice(&request_id.to_be_bytes());
    header[4..6].copy_from_slice(&(content_len as u16).to_be_bytes());
    header[6] = padding_len as u8;
    header[7] = 0;

    stream.write_all(&header).await?;
    if !content.is_empty() {
        stream.write_all(content).await?;
    }
    if padding_len > 0 {
        let pad = [0u8; 8];
        stream.write_all(&pad[..padding_len]).await?;
    }
    Ok(())
}

fn encode_params(params: &BTreeMap<String, String>) -> Vec<u8> {
    let mut out = Vec::with_capacity(1024);
    for (k, v) in params {
        write_fcgi_len(&mut out, k.len());
        write_fcgi_len(&mut out, v.len());
        out.extend_from_slice(k.as_bytes());
        out.extend_from_slice(v.as_bytes());
    }
    out
}

fn write_fcgi_len(buf: &mut Vec<u8>, len: usize) {
    if len < 128 {
        buf.push(len as u8);
    } else {
        let encoded = (len as u32) | 0x8000_0000;
        buf.extend_from_slice(&encoded.to_be_bytes());
    }
}

pub fn parse_cgi_output(raw: &[u8]) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let (header_bytes, body_bytes) = if let Some(idx) = find_subslice(raw, b"\r\n\r\n") {
        (&raw[..idx], &raw[idx + 4..])
    } else if let Some(idx) = find_subslice(raw, b"\n\n") {
        (&raw[..idx], &raw[idx + 2..])
    } else {
        return (200, vec![("Content-Type".to_string(), "text/html; charset=utf-8".to_string())], raw.to_vec());
    };

    let header_str = String::from_utf8_lossy(header_bytes);
    let mut status: u16 = 200;
    let mut headers = Vec::new();
    let mut has_location = false;

    for line in header_str.lines() {
        let trimmed = line.trim_end_matches('\r');
        let Some((name, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = name.trim();
        let val = value.trim();
        if key.eq_ignore_ascii_case("status") {
            if let Some(code_str) = val.split_whitespace().next() {
                if let Ok(code) = code_str.parse::<u16>() {
                    status = code;
                }
            }
            continue;
        }
        if key.eq_ignore_ascii_case("location") {
            has_location = true;
        }
        headers.push((key.to_string(), val.to_string()));
    }

    if status == 200 && has_location {
        status = 302;
    }

    (status, headers, body_bytes.to_vec())
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_and_multiple_cookies() {
        let raw = b"Status: 302 Found\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nLocation: /login\r\n\r\nhello";
        let (status, headers, body) = parse_cgi_output(raw);
        assert_eq!(status, 302);
        assert_eq!(headers.len(), 3);
        assert_eq!(body, b"hello");
    }

    #[test]
    fn encodes_long_param_lengths_correctly() {
        let mut buf = Vec::new();
        write_fcgi_len(&mut buf, 10);
        assert_eq!(buf, vec![10]);
        buf.clear();
        write_fcgi_len(&mut buf, 200);
        assert_eq!(buf.len(), 4);
        assert_eq!(buf[0] & 0x80, 0x80);
    }
}
