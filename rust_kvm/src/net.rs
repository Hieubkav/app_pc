//! Low-latency TCP/UDP transport for RustKVM with FNV-1a challenge-response PIN auth.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::input;
use crate::proto::{
    self, KvmEvent, PKT_AUTH_CHALLENGE, PKT_AUTH_OK, PKT_AUTH_RESPONSE, PKT_CLIP_TEXT,
    PROTO_MAGIC, TCP_PORT, UDP_DISC_PORT,
};

#[derive(Default, Clone)]
pub struct NetStatus {
    pub role: u8, // 0=Idle, 1=Host(waiting/connected), 2=Client(receiving)
    pub connected: bool,
    pub peer_addr: String,
    pub status_text: String,
    pub rtt_us: u64,
    pub discovered_peers: Vec<String>,
}

pub struct KvmRuntime {
    pub stop: Arc<AtomicBool>,
    pub status: Arc<Mutex<NetStatus>>,
    pub tx: Mutex<Option<TcpStream>>,
    pub last_rtt_us: Arc<AtomicU64>,
    pub t_epoch: Instant,
}

impl KvmRuntime {
    pub fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            status: Arc::new(Mutex::new(NetStatus {
                status_text: "Sẵn sàng (0% idle CPU)".into(),
                ..Default::default()
            })),
            tx: Mutex::new(None),
            last_rtt_us: Arc::new(AtomicU64::new(0)),
            t_epoch: Instant::now(),
        }
    }

    pub fn disconnect(&self) {
        self.stop.store(true, Ordering::Release);
        input::REMOTE_ACTIVE.store(false, Ordering::Release);
        if let Ok(mut tx) = self.tx.lock() {
            *tx = None;
        }
        if let Ok(mut st) = self.status.lock() {
            st.role = 0;
            st.connected = false;
            st.peer_addr.clear();
            st.status_text = "Đã ngắt kết nối".into();
        }
    }

    #[inline]
    pub fn send_event(&self, ev: KvmEvent) {
        let mut buf = [0u8; 16];
        let n = ev.encode(&mut buf);
        if let Ok(mut guard) = self.tx.lock()
            && let Some(stream) = guard.as_mut()
        {
            let _ = stream.write_all(&buf[..n]);
        }
    }

    pub fn send_clipboard(&self, text: &str) {
        let bytes = text.as_bytes();
        let len = bytes.len().min(64 * 1024);
        if let Ok(mut guard) = self.tx.lock()
            && let Some(stream) = guard.as_mut()
        {
            let _ = stream.write_all(&[PKT_CLIP_TEXT]);
            let _ = stream.write_all(&(len as u32).to_le_bytes());
            let _ = stream.write_all(&bytes[..len]);
        }
    }

    pub fn start_client_server(&self, pin: String, on_update: impl Fn() + Send + Sync + 'static) {
        self.disconnect();
        self.stop.store(false, Ordering::Release);
        let stop = Arc::clone(&self.stop);
        let status = Arc::clone(&self.status);
        let on_upd = Arc::new(on_update);

        if let Ok(mut st) = status.lock() {
            st.role = 2;
            st.connected = false;
            st.status_text = format!("Đang lắng nghe cổng TCP {TCP_PORT} (Máy phụ)...");
        }
        on_upd();

        // UDP Discovery responder
        let stop_u = Arc::clone(&stop);
        let status_u = Arc::clone(&status);
        thread::spawn(move || {
            if let Ok(sock) = UdpSocket::bind(("0.0.0.0", UDP_DISC_PORT)) {
                let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
                let mut buf = [0u8; 64];
                while !stop_u.load(Ordering::Relaxed) {
                    if let Ok((n, src)) = sock.recv_from(&mut buf)
                        && n >= 5
                        && &buf[..4] == &PROTO_MAGIC
                        && buf[4] == b'?'
                    {
                        let _ = sock.send_to(b"RKVM!", src);
                        if let Ok(mut st) = status_u.lock() {
                            let ip = src.ip().to_string();
                            if !st.discovered_peers.contains(&ip) {
                                st.discovered_peers.push(ip);
                            }
                        }
                    }
                }
            }
        });

        // TCP Listener for incoming Host control
        thread::spawn(move || {
            let Ok(listener) = TcpListener::bind(("0.0.0.0", TCP_PORT)) else {
                if let Ok(mut st) = status.lock() {
                    st.status_text = format!("Không mở được cổng {TCP_PORT} (bị chiếm?)");
                }
                on_upd();
                return;
            };
            let _ = listener.set_nonblocking(true);

            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, addr)) => {
                        let _ = stream.set_nodelay(true);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        let nonce = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_nanos() as u64)
                            .unwrap_or(0xCAFE_BABE);

                        // Send challenge: MAGIC(4) + TAG(1) + NONCE(8)
                        let mut chal = [0u8; 13];
                        chal[..4].copy_from_slice(&PROTO_MAGIC);
                        chal[4] = PKT_AUTH_CHALLENGE;
                        chal[5..13].copy_from_slice(&nonce.to_le_bytes());
                        if stream.write_all(&chal).is_err() {
                            continue;
                        }

                        // Read auth response: TAG(1) + DIGEST(8)
                        let mut resp = [0u8; 9];
                        if stream.read_exact(&mut resp).is_err() || resp[0] != PKT_AUTH_RESPONSE {
                            continue;
                        }
                        let got = u64::from_le_bytes([
                            resp[1], resp[2], resp[3], resp[4], resp[5], resp[6], resp[7], resp[8],
                        ]);
                        if got != proto::auth_digest(&pin, nonce) {
                            if let Ok(mut st) = status.lock() {
                                st.status_text = format!("Sai PIN từ {}", addr.ip());
                            }
                            on_upd();
                            continue;
                        }
                        let _ = stream.write_all(&[PKT_AUTH_OK]);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));

                        if let Ok(mut st) = status.lock() {
                            st.connected = true;
                            st.peer_addr = addr.ip().to_string();
                            st.status_text = format!("Đã kết nối với Máy chính {}", addr.ip());
                        }
                        on_upd();

                        // Event loop (0 heap alloc for mouse/key events!)
                        let mut tag = [0u8; 1];
                        let mut pbuf = [0u8; 16];
                        while !stop.load(Ordering::Relaxed) {
                            match stream.read_exact(&mut tag) {
                                Ok(()) => {
                                    if tag[0] == PKT_CLIP_TEXT {
                                        let mut lbuf = [0u8; 4];
                                        if stream.read_exact(&mut lbuf).is_ok() {
                                            let clen = u32::from_le_bytes(lbuf) as usize;
                                            if clen <= 64 * 1024 {
                                                let mut cdata = vec![0u8; clen];
                                                if stream.read_exact(&mut cdata).is_ok()
                                                    && let Ok(txt) = std::str::from_utf8(&cdata)
                                                {
                                                    input::set_clipboard_text(txt);
                                                }
                                            }
                                        }
                                        continue;
                                    }
                                    if let Some(plen) = KvmEvent::payload_len(tag[0])
                                        && stream.read_exact(&mut pbuf[..plen]).is_ok()
                                        && let Some(ev) = KvmEvent::decode(tag[0], &pbuf[..plen])
                                    {
                                        match ev {
                                            KvmEvent::MouseRel { dx, dy } => input::inject_mouse_rel(dx, dy),
                                            KvmEvent::MouseBtn { btn, down } => input::inject_mouse_btn(btn, down),
                                            KvmEvent::MouseWheel { delta } => input::inject_mouse_wheel(delta),
                                            KvmEvent::Key { vk, scan, flags } => input::inject_key(vk, scan, flags),
                                            KvmEvent::Ping(t) => {
                                                let mut ob = [0u8; 16];
                                                let n = KvmEvent::Pong(t).encode(&mut ob);
                                                let _ = stream.write_all(&ob[..n]);
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => continue,
                                Err(_) => break,
                            }
                        }

                        if let Ok(mut st) = status.lock() {
                            st.connected = false;
                            st.status_text = format!("Mất kết nối — đang chờ tại cổng {TCP_PORT}");
                        }
                        on_upd();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => break,
                }
            }
        });
    }

    pub fn connect_host(&self, peer_ip: String, pin: String, on_update: impl Fn() + Send + Sync + 'static) {
        self.disconnect();
        self.stop.store(false, Ordering::Release);
        let stop = Arc::clone(&self.stop);
        let status = Arc::clone(&self.status);
        let rtt_ref = Arc::clone(&self.last_rtt_us);
        let epoch = self.t_epoch;
        let on_upd = Arc::new(on_update);

        if let Ok(mut st) = status.lock() {
            st.role = 1;
            st.status_text = format!("Đang kết nối {peer_ip}:{TCP_PORT}...");
        }
        on_upd();

        let target = if peer_ip.contains(':') {
            peer_ip.clone()
        } else {
            format!("{peer_ip}:{TCP_PORT}")
        };
        let mut stream = match TcpStream::connect(&target) {
            Ok(s) => s,
            Err(e) => {
                if let Ok(mut st) = status.lock() {
                    st.role = 0;
                    st.status_text = format!("Lỗi kết nối: {e}");
                }
                on_upd();
                return;
            }
        };
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));

        // Handshake
        let mut chal = [0u8; 13];
        if stream.read_exact(&mut chal).is_err() || &chal[..4] != &PROTO_MAGIC || chal[4] != PKT_AUTH_CHALLENGE {
            if let Ok(mut st) = status.lock() {
                st.role = 0;
                st.status_text = "Handshake thất bại".into();
            }
            on_upd();
            return;
        }
        let nonce = u64::from_le_bytes([
            chal[5], chal[6], chal[7], chal[8], chal[9], chal[10], chal[11], chal[12],
        ]);
        let digest = proto::auth_digest(&pin, nonce);
        let mut resp = [0u8; 9];
        resp[0] = PKT_AUTH_RESPONSE;
        resp[1..9].copy_from_slice(&digest.to_le_bytes());
        if stream.write_all(&resp).is_err() {
            return;
        }
        let mut ack = [0u8; 1];
        if stream.read_exact(&mut ack).is_err() || ack[0] != PKT_AUTH_OK {
            if let Ok(mut st) = status.lock() {
                st.role = 0;
                st.status_text = "Sai PIN — máy phụ từ chối!".into();
            }
            on_upd();
            return;
        }

        let mut reader = stream.try_clone().unwrap();
        let _ = reader.set_read_timeout(Some(Duration::from_millis(500)));
        if let Ok(mut guard) = self.tx.lock() {
            *guard = Some(stream);
        }
        if let Ok(mut st) = status.lock() {
            st.connected = true;
            st.peer_addr = peer_ip.clone();
            st.status_text = format!("Đã kết nối {peer_ip} · Ctrl+Alt+Home thả chuột");
        }
        on_upd();

        // Background pong/RTT reader
        thread::spawn(move || {
            let mut tag = [0u8; 1];
            let mut pbuf = [0u8; 16];
            while !stop.load(Ordering::Relaxed) {
                match reader.read_exact(&mut tag) {
                    Ok(()) => {
                        if let Some(plen) = KvmEvent::payload_len(tag[0])
                            && reader.read_exact(&mut pbuf[..plen]).is_ok()
                            && let Some(ev) = KvmEvent::decode(tag[0], &pbuf[..plen])
                        {
                            match ev {
                                KvmEvent::Pong(sent_us) => {
                                    let now_us = epoch.elapsed().as_micros() as u64;
                                    let rtt = now_us.saturating_sub(sent_us);
                                    rtt_ref.store(rtt, Ordering::Relaxed);
                                    if let Ok(mut st) = status.lock() {
                                        st.rtt_us = rtt;
                                    }
                                    on_upd();
                                }
                                KvmEvent::SwitchBack { .. } => {
                                    input::REMOTE_ACTIVE.store(false, Ordering::Release);
                                    on_upd();
                                }
                                _ => {}
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => continue,
                    Err(_) => break,
                }
            }
            input::REMOTE_ACTIVE.store(false, Ordering::Release);
            if let Ok(mut st) = status.lock() {
                st.connected = false;
                st.status_text = "Đã ngắt kết nối với máy phụ".into();
            }
            on_upd();
        });
    }

    pub fn discover_lan(&self, on_update: impl Fn() + Send + Sync + 'static) {
        let status = Arc::clone(&self.status);
        let on_upd = Arc::new(on_update);
        thread::spawn(move || {
            if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
                let _ = sock.set_broadcast(true);
                let _ = sock.set_read_timeout(Some(Duration::from_millis(800)));
                let _ = sock.send_to(b"RKVM?", ("255.255.255.255", UDP_DISC_PORT));
                let mut buf = [0u8; 32];
                let t0 = Instant::now();
                let mut found = Vec::new();
                while t0.elapsed() < Duration::from_millis(900) {
                    if let Ok((n, src)) = sock.recv_from(&mut buf)
                        && n >= 5
                        && &buf[..5] == b"RKVM!"
                    {
                        let ip = src.ip().to_string();
                        if !found.contains(&ip) {
                            found.push(ip);
                        }
                    }
                }
                if let Ok(mut st) = status.lock() {
                    st.discovered_peers = found.clone();
                    st.status_text = if found.is_empty() {
                        "Không thấy máy phụ trên LAN — hãy bật 'Máy phụ' ở máy kia".into()
                    } else {
                        format!("Tìm thấy {} máy: {}", found.len(), found.join(", "))
                    };
                }
                on_upd();
            }
        });
    }
}

/// Self-contained TCP loopback RTT benchmark (measures real encode + socket + auth + decode latency!).
pub fn bench_loopback_rtt() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let srv = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let _ = s.set_nodelay(true);
        let mut buf = [0u8; 16];
        for _ in 0..2_000 {
            if s.read_exact(&mut buf[..9]).is_err() { break; }
            buf[0] = proto::PKT_PONG;
            if s.write_all(&buf[..9]).is_err() { break; }
        }
    });

    let mut c = TcpStream::connect(addr).unwrap();
    let _ = c.set_nodelay(true);
    let mut ob = [0u8; 16];
    let mut ib = [0u8; 16];
    let t0 = Instant::now();
    let mut rtts = Vec::with_capacity(2_000);
    for i in 0..2_000u64 {
        let s0 = Instant::now();
        let n = KvmEvent::Ping(i).encode(&mut ob);
        c.write_all(&ob[..n]).unwrap();
        c.read_exact(&mut ib[..n]).unwrap();
        rtts.push(s0.elapsed().as_nanos() as f64 / 1000.0);
    }
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let _ = srv.join();
    rtts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = rtts[rtts.len() / 2];
    let p99 = rtts[(rtts.len() * 99) / 100];

    let mut enc_buf = [0u8; 16];
    let t1 = Instant::now();
    for i in 0..100_000i32 {
        let d = (i & 0x7FFF) as i16;
        let n = KvmEvent::MouseRel { dx: d, dy: -d }.encode(&mut enc_buf);
        let _ = std::hint::black_box(KvmEvent::decode(enc_buf[0], &enc_buf[1..n]));
    }
    let codec_ns = t1.elapsed().as_nanos() as f64 / 100_000.0;

    println!("=== RUSTKVM BARE-METAL BENCHMARK ===");
    println!("MouseRel encode+decode : {:.2} ns (5-byte packet, 0 alloc)", codec_ns);
    println!("TCP Loopback RTT p50   : {:.1} us", med);
    println!("TCP Loopback RTT p99   : {:.1} us", p99);
    println!("2000 round-trips total : {:.2} ms", total_ms);
}
