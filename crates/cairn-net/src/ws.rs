//! Pure-Rust RFC 6455 WebSocket handshake builder & frame codec (client masking supported).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsOpcode {
    Text = 0x1,
    Binary = 0x2,
    Close = 0x8,
    Ping = 0x9,
    Pong = 0xA,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsFrame {
    pub opcode: WsOpcode,
    pub payload: Vec<u8>,
}

/// Build an RFC 6455 HTTP/1.1 Upgrade request using a caller-provided 16-byte nonce.
pub fn build_handshake_request(host: &str, path: &str, key_b64: &str) -> String {
    let p = if path.is_empty() { "/" } else { path };
    format!(
        "GET {p} HTTP/1.1\r\n\
         Host: {host}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {key_b64}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    )
}

/// Encode a single masked client-to-server RFC 6455 WebSocket frame.
pub fn encode_client_frame(opcode: WsOpcode, payload: &[u8], mask_key: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | (opcode as u8)); // FIN = 1
    let len = payload.len();
    if len <= 125 {
        out.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask_key);
    for (i, &b) in payload.iter().enumerate() {
        out.push(b ^ mask_key[i % 4]);
    }
    out
}

/// Decode a single server or client RFC 6455 frame from `buf`, returning `(frame, bytes_consumed)`.
pub fn decode_frame(buf: &[u8]) -> Option<(WsFrame, usize)> {
    if buf.len() < 2 {
        return None;
    }
    let op_raw = buf[0] & 0x0F;
    let opcode = match op_raw {
        0x1 => WsOpcode::Text,
        0x2 => WsOpcode::Binary,
        0x8 => WsOpcode::Close,
        0x9 => WsOpcode::Ping,
        0xA => WsOpcode::Pong,
        _ => return None,
    };
    let masked = (buf[1] & 0x80) != 0;
    let mut offset = 2usize;
    let len = match buf[1] & 0x7F {
        126 => {
            if buf.len() < 4 {
                return None;
            }
            offset = 4;
            u16::from_be_bytes([buf[2], buf[3]]) as usize
        }
        127 => {
            if buf.len() < 10 {
                return None;
            }
            offset = 10;
            u64::from_be_bytes(buf[2..10].try_into().ok()?) as usize
        }
        n => n as usize,
    };
    let mask = if masked {
        if buf.len() < offset + 4 {
            return None;
        }
        let m = [
            buf[offset],
            buf[offset + 1],
            buf[offset + 2],
            buf[offset + 3],
        ];
        offset += 4;
        Some(m)
    } else {
        None
    };
    if buf.len() < offset + len {
        return None;
    }
    let mut payload = buf[offset..offset + len].to_vec();
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
    Some((WsFrame { opcode, payload }, offset + len))
}
