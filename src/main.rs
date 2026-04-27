use clap::Parser;
use std::io::{self, stdin, stdout, Write};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use aes_gcm::{Aes256Gcm, Key, Nonce, KeyInit};
use aes_gcm::aead::Aead;
use typenum::U12;
use tokio::net::UdpSocket;
use tokio::sync::RwLock;
use tokio::time::timeout;

const BUFFER_SIZE: usize = 1024;
const KEY: &str = "testkey123456";
const DEFAULT_SEND_ADDR: &str = "127.0.0.1:4242";
const DEFAULT_PORT: u16 = 4242;
const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Address to send messages to
    #[arg(value_name = "ADDRESS")]
    send_address: Option<String>,

    /// Port to listen on (default: 4242)
    #[clap(short, long)]
    listen_port: Option<u16>,
}

fn setup_cipher() -> (Aes256Gcm, Nonce<U12>) {
    let mut key = KEY.as_bytes().to_vec();
    key.resize(32, 0);
    
    // load current date as nonce (YYYYMMDD)
    let now = chrono::Utc::now();
    let nonce_bytes = now.format("%Y%m%d").to_string().into_bytes();
    let mut nonce_bytes = nonce_bytes;
    nonce_bytes.resize(12, 0);
    let nonce = Nonce::<U12>::clone_from_slice(&nonce_bytes);

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    (cipher, nonce)
}

async fn run_receiver(
    socket: Arc<UdpSocket>,
    cipher: Aes256Gcm,
    nonce: Nonce<U12>,
    partner_addr: Arc<RwLock<String>>,
) {
    let mut buf = [0u8; BUFFER_SIZE];

    loop {
        if let Ok((len, _addr)) = socket.recv_from(&mut buf).await {
            let message = buf[..len].to_vec();

            if message == b"connected" {
                println!("someone connected");
                println!("changing partner address to {}", _addr);

                {
                    let mut current_partner = partner_addr.write().await;
                    *current_partner = _addr.to_string();
                }

                // reply to confirm connection
                let _ = socket.send_to(b"connected", _addr).await;
                
                continue;
            }

            match cipher.decrypt(&nonce, message.as_ref()) {
                Ok(data) => println!("{}", String::from_utf8_lossy(&data)),
                Err(err) => eprintln!("Failed to decrypt message: {}", err),
            }
        }
    }
}

async fn run_sender(
    socket: Arc<UdpSocket>,
    cipher: Aes256Gcm,
    nonce: Nonce<U12>,
    partner_addr: Arc<RwLock<String>>,
) -> io::Result<()> {
    loop {
        let mut input = String::new();
        print!("> ");
        stdout().flush()?;
        stdin().read_line(&mut input)?;

        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        if let Ok(encrypted) = cipher.encrypt(&nonce, input.as_bytes()) {
            let send_address = partner_addr.read().await.clone();
            let _ = socket.send_to(&encrypted, &send_address).await;
        }
    }
}

async fn find_partner(port: u16) -> Option<String> {
    let socket = match UdpSocket::bind("0.0.0.0:0").await {
        Ok(socket) => socket,
        Err(err) => {
            eprintln!("Failed to bind discovery socket: {}", err);
            return None;
        }
    };

    if let Err(err) = socket.set_broadcast(true) {
        eprintln!("Failed to enable broadcast on discovery socket: {}", err);
        return None;
    }

    let broadcast_addr = format!("255.255.255.255:{}", port);
    let mut buf = [0u8; BUFFER_SIZE];

    // Try a few times to increase the chance of finding peers quickly.
    for _ in 0..3 {
        if let Err(err) = socket.send_to(b"connected", &broadcast_addr).await {
            eprintln!("Failed to send discovery broadcast: {}", err);
            continue;
        }

        if let Ok(Ok((len, addr))) = timeout(DISCOVERY_TIMEOUT, socket.recv_from(&mut buf)).await {
            if &buf[..len] == b"connected" {
                println!("Partner found at {}", addr);
                return Some(addr.to_string());
            }
        }
    }

    None
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let args = Args::parse();

    let listen_port = args
        .listen_port
        .unwrap_or(DEFAULT_PORT);
    let listen_addr = format!("0.0.0.0:{}", listen_port);
    let mut send_addr = match args.send_address.clone() {
        Some(addr) => addr,
        None => DEFAULT_SEND_ADDR.to_string(),
    };
    
    // find partner if send address is not provided
    if args.send_address.is_none() {
        let port = send_addr.split(':').last().unwrap_or("4242").parse::<u16>().unwrap_or(4242);
        send_addr = find_partner(port).await.unwrap_or(send_addr);
    }

    println!("Listening on: {}", listen_addr);
    println!("Sending to: {}", send_addr);

    let socket = Arc::new(UdpSocket::bind(listen_addr.parse::<SocketAddr>().unwrap()).await?);
    let partner_addr = Arc::new(RwLock::new(send_addr.clone()));

    let (cipher, nonce) = setup_cipher();

    // Spawn receiver task
    let recv_socket = socket.clone();
    let recv_cipher = cipher.clone();
    let recv_nonce = nonce.clone();
    let recv_partner_addr = partner_addr.clone();

    tokio::spawn(async move {
        run_receiver(recv_socket, recv_cipher, recv_nonce, recv_partner_addr).await;
    });

    // Run sender in main task
    let send_cipher = cipher.clone();
    run_sender(socket, send_cipher, nonce, partner_addr).await
}
