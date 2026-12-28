//! Short-lived RFC 6455 client for the installed CLI's local control proxy.
//! The proxy forwards bytes unchanged. No TCP listener or credentials are needed.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_SHA1_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash,
};

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    // SAFETY: the output buffer holds N bytes for the entire call.
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            N as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err(Error::Privacy);
    }
    Ok(bytes)
}
fn accept(key: &str) -> Result<String> {
    // RFC 6455 section 4.2.2 requires exactly this GUID and digest.
    let bytes = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let mut digest = [0u8; 20];
    // SAFETY: there is no key buffer, and both slices outlive this call.
    if unsafe {
        BCryptHash(
            BCRYPT_SHA1_ALG_HANDLE,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            bytes.len() as u32,
            digest.as_mut_ptr(),
            20,
        )
    } != 0
    {
        return Err(Error::Privacy);
    }
    Ok(STANDARD.encode(digest))
}

pub(super) fn upgrade(out: &mut impl Write) -> Result<String> {
    let key = STANDARD.encode(random::<16>()?);
    write!(
        out,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )?;
    out.flush()?;
    accept(&key)
}
pub(super) fn verify(reader: &mut impl BufRead, expected: &str) -> Result<()> {
    let mut limited = reader.take(8192);
    let mut header = String::new();
    limited.read_line(&mut header)?;
    if !header.starts_with("HTTP/1.1 101 ") {
        return Err(Error::Invalid);
    }
    let (mut connection, mut upgrade, mut valid) = (false, false, false);
    loop {
        header.clear();
        if limited.read_line(&mut header)? == 0 {
            return Err(Error::Invalid);
        }
        if header == "\r\n" {
            break;
        }
        let (name, value) = header.trim_end().split_once(':').ok_or(Error::Invalid)?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "upgrade" => upgrade = value.eq_ignore_ascii_case("websocket"),
            "connection" => {
                connection = value
                    .split(',')
                    .any(|s| s.trim().eq_ignore_ascii_case("upgrade"))
            }
            "sec-websocket-accept" if !valid && value == expected => valid = true,
            "sec-websocket-accept" | "sec-websocket-extensions" | "sec-websocket-protocol" => {
                return Err(Error::Invalid);
            }
            _ => {}
        }
    }
    if valid && connection && upgrade {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}

pub(super) fn send(out: &mut impl Write, op: u8, bytes: &[u8]) -> Result<()> {
    let mask = random::<4>()?;
    let mut frame = Vec::with_capacity(bytes.len() + 14);
    frame.push(0x80 | op);
    match bytes.len() {
        0..=125 => frame.push(128 | bytes.len() as u8),
        126..=65535 => {
            frame.push(254);
            frame.extend((bytes.len() as u16).to_be_bytes())
        }
        n => {
            frame.push(255);
            frame.extend((n as u64).to_be_bytes())
        }
    }
    frame.extend(mask);
    frame.extend(bytes.iter().enumerate().map(|(i, v)| v ^ mask[i % 4]));
    out.write_all(&frame)?;
    out.flush()?;
    Ok(())
}

pub(super) fn read(input: &mut impl Read, tx: &mpsc::SyncSender<Wire>) -> Result<()> {
    let mut body = Vec::new();
    let mut more = false;
    loop {
        let mut header = [0; 2];
        input.read_exact(&mut header)?;
        let op = header[0] & 15;
        let fin = header[0] & 128 != 0;
        if header[0] & 112 != 0 || header[1] & 128 != 0 {
            return Err(Error::Invalid);
        }
        let len = match header[1] {
            126 => {
                let mut n = [0; 2];
                input.read_exact(&mut n)?;
                u16::from_be_bytes(n) as u64
            }
            127 => {
                let mut n = [0; 8];
                input.read_exact(&mut n)?;
                u64::from_be_bytes(n)
            }
            n => n as u64,
        };
        if len > MAX_LINE || (op >= 8 && (!fin || len > 125)) {
            return Err(Error::Invalid);
        }
        if op >= 8 {
            let mut data = vec![0; len as usize];
            input.read_exact(&mut data)?;
            match op {
                8 => return Ok(()),
                9 => tx.send(Wire::Ping(data)).map_err(|_| Error::Cancelled)?,
                10 => {}
                _ => return Err(Error::Invalid),
            }
            continue;
        }
        if !matches!((op, more), (0, true) | (1, false)) || body.len() as u64 + len > MAX_LINE {
            return Err(Error::Invalid);
        }
        let n = body.len();
        body.resize(n + len as usize, 0);
        input.read_exact(&mut body[n..])?;
        more = !fin;
        if fin {
            let msg: Value = serde_json::from_slice(&body).map_err(|_| Error::Invalid)?;
            // The control connection never handles interactive requests.
            if msg.get("id").is_some() && msg.get("method").is_none() {
                tx.send(Wire::Message(msg)).map_err(|_| Error::Cancelled)?;
            }
            body.clear();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handshake_and_fragmentation() {
        let expected = accept("dGhlIHNhbXBsZSBub25jZQ==").unwrap();
        assert_eq!(expected, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        let h = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: upgrade\r\nSec-WebSocket-Accept: {expected}\r\n\r\n"
        );
        verify(&mut h.as_bytes(), &expected).unwrap();
        assert!(verify(&mut h.as_bytes(), "bad").is_err());
        let (tx, rx) = mpsc::sync_channel(3);
        read(
            &mut &b"\x01\x05{\"id\"\x89\x01X\x80\x03:1}\x88\x00"[..],
            &tx,
        )
        .unwrap();
        assert!(matches!(rx.try_recv(),Ok(Wire::Ping(data)) if data==b"X"));
        assert!(matches!(rx.try_recv(),Ok(Wire::Message(msg)) if msg["id"]==1));
        assert!(read(&mut &b"\x81\x7f\xff\xff\xff\xff\xff\xff\xff\xff"[..], &tx).is_err());
    }
    #[test]
    fn client_frames_are_masked() {
        for n in [9usize, 126, 70000] {
            let mut data = Vec::new();
            send(&mut data, 1, &vec![33; n]).unwrap();
            assert_eq!(data[0], 0x81);
            assert_ne!(data[1] & 128, 0);
            let start = data.len() - n;
            assert!(
                data[start..]
                    .iter()
                    .enumerate()
                    .all(|(i, b)| b ^ data[start - 4 + i % 4] == 33)
            );
        }
    }
}
