//! Compact binary wire protocol for zero-alloc low-latency LAN KVM.
//! Authenticated via FNV-1a 64-bit challenge-response with shared PIN.

pub const TCP_PORT: u16 = 15100;
pub const UDP_DISC_PORT: u16 = 15101;
pub const PROTO_MAGIC: [u8; 4] = *b"RKVM";

pub const PKT_AUTH_CHALLENGE: u8 = 1;
pub const PKT_AUTH_RESPONSE: u8 = 2;
pub const PKT_AUTH_OK: u8 = 3;
pub const PKT_MOUSE_ABS: u8 = 10;     // u16 nx (0..65535), u16 ny (0..65535)
pub const PKT_MOUSE_REL: u8 = 11;     // i16 dx, i16 dy
pub const PKT_MOUSE_BTN: u8 = 12;     // u8 btn (0=L,1=R,2=M), u8 down (0/1)
pub const PKT_MOUSE_WHEEL: u8 = 13;   // i16 delta
pub const PKT_KEY: u8 = 14;           // u16 vk, u16 scan, u8 flags (bit0=up, bit1=ext)
pub const PKT_SWITCH_BACK: u8 = 20;   // i16 exit_y_norm
pub const PKT_PING: u8 = 30;          // u64 t_ns
pub const PKT_PONG: u8 = 31;          // u64 t_ns
pub const PKT_CLIP_TEXT: u8 = 40;     // u32 len + utf8 bytes

#[inline]
pub fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[inline]
pub fn auth_digest(pin: &str, nonce: u64) -> u64 {
    let mut buf = [0u8; 72];
    let pb = pin.as_bytes();
    let n = pb.len().min(64);
    buf[..n].copy_from_slice(&pb[..n]);
    buf[n..n + 8].copy_from_slice(&nonce.to_le_bytes());
    fnv1a_64(&buf[..n + 8])
}

/// Fixed-size stack-allocated event packet (16 bytes, zero heap alloc!).
#[derive(Debug, Clone, Copy)]
pub enum KvmEvent {
    MouseRel { dx: i16, dy: i16 },
    MouseBtn { btn: u8, down: bool },
    MouseWheel { delta: i16 },
    Key { vk: u16, scan: u16, flags: u8 },
    SwitchBack { y_norm: u16 },
    Ping(u64),
    Pong(u64),
}

impl KvmEvent {
    /// Encodes into a fixed stack buffer, returns byte length written.
    #[inline]
    pub fn encode(&self, out: &mut [u8; 16]) -> usize {
        match *self {
            KvmEvent::MouseRel { dx, dy } => {
                out[0] = PKT_MOUSE_REL;
                out[1..3].copy_from_slice(&dx.to_le_bytes());
                out[3..5].copy_from_slice(&dy.to_le_bytes());
                5
            }
            KvmEvent::MouseBtn { btn, down } => {
                out[0] = PKT_MOUSE_BTN;
                out[1] = btn;
                out[2] = u8::from(down);
                3
            }
            KvmEvent::MouseWheel { delta } => {
                out[0] = PKT_MOUSE_WHEEL;
                out[1..3].copy_from_slice(&delta.to_le_bytes());
                3
            }
            KvmEvent::Key { vk, scan, flags } => {
                out[0] = PKT_KEY;
                out[1..3].copy_from_slice(&vk.to_le_bytes());
                out[3..5].copy_from_slice(&scan.to_le_bytes());
                out[5] = flags;
                6
            }
            KvmEvent::SwitchBack { y_norm } => {
                out[0] = PKT_SWITCH_BACK;
                out[1..3].copy_from_slice(&y_norm.to_le_bytes());
                3
            }
            KvmEvent::Ping(t) => {
                out[0] = PKT_PING;
                out[1..9].copy_from_slice(&t.to_le_bytes());
                9
            }
            KvmEvent::Pong(t) => {
                out[0] = PKT_PONG;
                out[1..9].copy_from_slice(&t.to_le_bytes());
                9
            }
        }
    }

    #[inline]
    pub fn payload_len(tag: u8) -> Option<usize> {
        match tag {
            PKT_MOUSE_REL => Some(4),
            PKT_MOUSE_BTN => Some(2),
            PKT_MOUSE_WHEEL => Some(2),
            PKT_KEY => Some(5),
            PKT_SWITCH_BACK => Some(2),
            PKT_PING | PKT_PONG => Some(8),
            PKT_MOUSE_ABS => Some(4),
            _ => None,
        }
    }

    #[inline]
    pub fn decode(tag: u8, p: &[u8]) -> Option<Self> {
        match tag {
            PKT_MOUSE_REL if p.len() >= 4 => Some(KvmEvent::MouseRel {
                dx: i16::from_le_bytes([p[0], p[1]]),
                dy: i16::from_le_bytes([p[2], p[3]]),
            }),
            PKT_MOUSE_BTN if p.len() >= 2 => Some(KvmEvent::MouseBtn {
                btn: p[0],
                down: p[1] != 0,
            }),
            PKT_MOUSE_WHEEL if p.len() >= 2 => Some(KvmEvent::MouseWheel {
                delta: i16::from_le_bytes([p[0], p[1]]),
            }),
            PKT_KEY if p.len() >= 5 => Some(KvmEvent::Key {
                vk: u16::from_le_bytes([p[0], p[1]]),
                scan: u16::from_le_bytes([p[2], p[3]]),
                flags: p[4],
            }),
            PKT_SWITCH_BACK if p.len() >= 2 => Some(KvmEvent::SwitchBack {
                y_norm: u16::from_le_bytes([p[0], p[1]]),
            }),
            PKT_PING if p.len() >= 8 => Some(KvmEvent::Ping(u64::from_le_bytes([
                p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7],
            ]))),
            PKT_PONG if p.len() >= 8 => Some(KvmEvent::Pong(u64::from_le_bytes([
                p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7],
            ]))),
            _ => None,
        }
    }
}
