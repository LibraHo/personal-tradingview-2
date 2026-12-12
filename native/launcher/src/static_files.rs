//! Browser distribution files shared by the public and TLS listeners.
use crate::chart_http::{full, response, Body};
use hyper::{header::*, HeaderMap, Method, Response, StatusCode};
use md5::{Digest, Md5};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
    time::{Duration, UNIX_EPOCH},
};

type Span = (u64, u64); // start inclusive, end exclusive

fn text(code: StatusCode, message: &'static str) -> Response<Body> {
    response(code, "text/plain; charset=utf-8", message)
}

fn ranges(raw: &str, size: u64) -> Result<Vec<Span>, Response<Body>> {
    let Some((units, rest)) = raw.split_once('=') else {
        return Err(text(StatusCode::BAD_REQUEST, "Malformed range header."));
    };
    if !units.trim().eq_ignore_ascii_case("bytes") {
        return Err(text(StatusCode::BAD_REQUEST, "Only support bytes range"));
    }
    // Starlette recognizes digit runs on either side of a hyphen.
    let bytes = rest.as_bytes();
    let mut offset = 0;
    let mut found = Vec::new();
    while let Some(dash) = bytes[offset..]
        .iter()
        .position(|&c| c == b'-')
        .map(|v| v + offset)
    {
        let mut left = dash;
        while left > offset && bytes[left - 1].is_ascii_digit() {
            left -= 1;
        }
        let mut right = dash + 1;
        while right < bytes.len() && bytes[right].is_ascii_digit() {
            right += 1;
        }
        let number = |s: &str| s.parse::<u64>().unwrap_or(u64::MAX);
        let span = if left < dash {
            let start = number(&rest[left..dash]);
            let end = if right > dash + 1 {
                number(&rest[dash + 1..right]).saturating_add(1).min(size)
            } else {
                size
            };
            Some((start, end))
        } else if right > dash + 1 {
            Some((
                size.checked_sub(number(&rest[dash + 1..right]))
                    .unwrap_or(u64::MAX),
                size,
            ))
        } else {
            None
        };
        if let Some(span) = span {
            found.push(span);
        }
        offset = right;
    }
    if found.is_empty() {
        return Err(text(
            StatusCode::BAD_REQUEST,
            "Range header: range must be requested",
        ));
    }
    if found.iter().any(|&(start, _)| start >= size) {
        let mut res = text(StatusCode::RANGE_NOT_SATISFIABLE, "");
        res.headers_mut()
            .insert(CONTENT_RANGE, format!("*/{size}").parse().unwrap());
        return Err(res);
    }
    if found.iter().any(|&(start, end)| start > end) {
        return Err(text(
            StatusCode::BAD_REQUEST,
            "Range header: start must be less than end",
        ));
    }
    let mut merged: Vec<Span> = Vec::new();
    for (start, end) in found {
        match merged.iter().position(|&(_, prev_end)| start <= prev_end) {
            Some(i) if end < merged[i].0 => merged.insert(i, (start, end)),
            Some(i) => merged[i] = (start.min(merged[i].0), end.max(merged[i].1)),
            None => merged.push((start, end)),
        }
    }
    Ok(merged)
}

fn read_part(file: &mut File, range: Span, bytes: &mut Vec<u8>) -> Option<()> {
    file.seek(SeekFrom::Start(range.0)).ok()?;
    let count = range.1 - range.0;
    (file.take(count).read_to_end(bytes).ok()? as u64 == count).then_some(())
}

// Only opt in for an explicit gzip offer. Keep byte ranges on the identity file.
fn accepts_gzip(headers: &HeaderMap) -> bool {
    if headers.contains_key(RANGE) {
        return false;
    }
    headers
        .get_all(ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|item| {
            let mut parts = item.split(';').map(str::trim);
            parts.next().is_some_and(|s| s.eq_ignore_ascii_case("gzip"))
                && parts.all(|s| {
                    s.split_once('=').is_some_and(|(k, v)| {
                        k.trim().eq_ignore_ascii_case("q")
                            && v.trim().parse::<f32>().is_ok_and(|q| q > 0.0 && q <= 1.0)
                    })
                })
        })
}

pub fn asset(
    index: &Path,
    path: &str,
    method: &Method,
    headers: &HeaderMap,
    js_mime: &str,
) -> Option<Response<Body>> {
    let relative = percent_encoding::percent_decode_str(path.strip_prefix("/assets/")?)
        .decode_utf8()
        .ok()?;
    let relative = Path::new(relative.as_ref());
    let directory = index.parent()?.join("assets").canonicalize().ok()?;
    // Let the original router normalize unusual or missing paths.
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let path = directory.join(relative).canonicalize().ok()?;
    if !path.starts_with(&directory) {
        return None;
    }
    // The image builds variants outside the public assets tree. Never compress
    // an API response, a session-specific HTML page or a user-uploaded file.
    let variant = if path.parent() == Some(&directory) && accepts_gzip(headers) {
        let sibling = directory.parent()?.join("gzip").join(path.file_name()?);
        sibling
            .canonicalize()
            .ok()
            .filter(|p| p == &sibling && p.is_file())
    } else {
        None
    };
    let mut res = match variant {
        Some(file) => {
            let mut res = serve_file(&file, method, headers, true, js_mime, true)?;
            res.headers_mut()
                .insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            res
        }
        None => serve(&path, method, headers, true, js_mime)?,
    };
    res.headers_mut()
        .append(VARY, HeaderValue::from_static("Accept-Encoding"));
    Some(res)
}

#[cfg(test)]
#[test]
fn static_gzip_negotiation() {
    let root = tempfile::tempdir().unwrap();
    let index = root.path().join("index.html");
    for (sub, bytes) in [("assets", "original"), ("gzip", "packed")] {
        let dir = root.path().join(sub);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("test.wasm"), bytes).unwrap();
    }
    let get = |h: &HeaderMap| asset(&index, "/assets/test.wasm", &Method::GET, h, "").unwrap();
    let mut h = HeaderMap::new();
    let plain = get(&h);
    assert_eq!(plain.headers()[VARY], "Accept-Encoding");
    assert_eq!(plain.headers()[CONTENT_LENGTH], "8");
    for value in ["br", "gzip;q=0, br", "gzip;q=0.00", "xgzip", "gzip;q=bad"] {
        h.insert(ACCEPT_ENCODING, value.parse().unwrap());
        assert!(!get(&h).headers().contains_key(CONTENT_ENCODING));
    }
    h.insert(ACCEPT_ENCODING, "deflate, GZip;q=0.8".parse().unwrap());
    h.insert(IF_NONE_MATCH, plain.headers()[ETAG].clone());
    h.insert(
        IF_MODIFIED_SINCE,
        "Sun, 06 Nov 2095 08:49:37 GMT".parse().unwrap(),
    );
    let packed = get(&h);
    assert_eq!(packed.status(), StatusCode::OK);
    assert_eq!(packed.headers()[CONTENT_ENCODING], "gzip");
    assert_eq!(packed.headers()[CONTENT_TYPE], "application/wasm");
    assert_eq!(packed.headers()[CONTENT_LENGTH], "6");
    h.insert(IF_NONE_MATCH, packed.headers()[ETAG].clone());
    assert_eq!(get(&h).status(), StatusCode::NOT_MODIFIED);
    h.insert(RANGE, "bytes=0-1".parse().unwrap());
    assert_eq!(get(&h).status(), StatusCode::PARTIAL_CONTENT);
    assert!(!get(&h).headers().contains_key(CONTENT_ENCODING));
}

pub fn serve(
    path: &Path,
    method: &Method,
    headers: &HeaderMap,
    conditional: bool,
    js_mime: &str,
) -> Option<Response<Body>> {
    serve_file(path, method, headers, conditional, js_mime, false)
}

fn serve_file(
    path: &Path,
    method: &Method,
    headers: &HeaderMap,
    conditional: bool,
    js_mime: &str,
    gzip: bool,
) -> Option<Response<Body>> {
    if !matches!(*method, Method::GET | Method::HEAD) {
        return None;
    }
    let mime = match path.extension()?.to_str()? {
        "js" if js_mime == "application/javascript" => "application/javascript",
        "js" if js_mime == "text/javascript" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "html" => "text/html; charset=utf-8",
        "wasm" => "application/wasm",
        _ => return None,
    };
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let size = meta.len();
    let stamp = UNIX_EPOCH.checked_add(Duration::from_secs(meta.mtime().try_into().ok()?))?;
    let modified = httpdate::fmt_http_date(stamp);
    let mtime = crate::legacy_json::float(meta.mtime() as f64 + meta.mtime_nsec() as f64 / 1e9)?;
    let etag = format!(
        "\"{:x}{}\"",
        Md5::digest(format!("{mtime}-{size}").as_bytes()),
        if gzip { "-gzip" } else { "" }
    );
    let h = |name: HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let cached = if let Some(v) = h(IF_NONE_MATCH) {
        v.split(',')
            .any(|t| t.trim_matches([' ', 'W', '/']) == etag)
    } else {
        h(IF_MODIFIED_SINCE)
            .and_then(|v| httpdate::parse_http_date(v).ok())
            .is_some_and(|v| v >= stamp)
    };
    if conditional && cached {
        let mut res = Response::new(full(""));
        *res.status_mut() = StatusCode::NOT_MODIFIED;
        res.headers_mut().insert(ETAG, etag.parse().ok()?);
        return Some(res);
    }
    let range = h(RANGE).filter(|_| h(IF_RANGE).is_none_or(|v| v == modified || v == etag));
    let spans = match range.map(|value| ranges(value, size)).transpose() {
        Ok(value) => value,
        Err(res) => return Some(res),
    };
    let head = method == Method::HEAD;
    let mut bytes = Vec::new();
    let mut content_range = None;
    let (status, length) = match spans.as_deref() {
        None => {
            if !head {
                read_part(&mut file, (0, size), &mut bytes)?;
            }
            (StatusCode::OK, size)
        }
        Some(&[(start, end)]) => {
            if !head {
                read_part(&mut file, (start, end), &mut bytes)?;
            }
            content_range = Some(format!("bytes {start}-{}/{size}", end - 1));
            (StatusCode::PARTIAL_CONTENT, end - start)
        }
        Some(parts) => {
            let mut nonce = [0u8; 13];
            File::open("/dev/urandom")
                .ok()?
                .read_exact(&mut nonce)
                .ok()?;
            let boundary: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
            content_range = Some(format!("multipart/byteranges; boundary={boundary}"));
            let mut length = 0;
            for &(start, end) in parts {
                let prefix = format!("--{boundary}\nContent-Type: {mime}\nContent-Range: bytes {start}-{}/{size}\n\n",end-1);
                length += prefix.len() as u64 + end - start + 1;
                if !head {
                    bytes.extend_from_slice(prefix.as_bytes());
                    read_part(&mut file, (start, end), &mut bytes)?;
                    bytes.push(b'\n');
                }
            }
            let suffix = format!("\n--{boundary}--\n");
            if !head {
                bytes.extend_from_slice(suffix.as_bytes());
            }
            (StatusCode::PARTIAL_CONTENT, length + suffix.len() as u64)
        }
    };
    let mut res = response(status, mime, bytes);
    let headers = res.headers_mut();
    headers.insert(CONTENT_LENGTH, length.into());
    headers.insert(ETAG, etag.parse().ok()?);
    headers.insert(LAST_MODIFIED, modified.parse().ok()?);
    headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Some(value) = content_range {
        headers.insert(CONTENT_RANGE, value.parse().ok()?);
    }
    Some(res)
}
