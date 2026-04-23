use clap::Parser;
use std::io::{self, stdin, stdout, Write};
use std::net::SocketAddr;
use std::sync::Arc;
use aes_gcm::{Aes256Gcm, Key, Nonce, KeyInit};
use aes_gcm::aead::Aead;
use typenum::U12;
use tokio::net::UdpSocket;

const BUFFER_SIZE: usize = 1024;
const KEY: &str = "testkey123456";
const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:4242";
const DEFAULT_SEND_ADDR: &str = "127.0.0.1:4242";

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Address to send messages to
    #[arg(value_name = "ADDRESS")]
    send_address: Option<String>,

    /// Address to listen on
    #[clap(short, long)]
    listen_address: Option<String>,
}

fn setup_cipher() -> (Aes256Gcm, Nonce<U12>) {
    let mut key = KEY.as_bytes().to_vec();
    key.resize(32, 0);

    let nonce_bytes = vec![0u8; 12];
    let nonce = Nonce::<U12>::clone_from_slice(&nonce_bytes);

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    (cipher, nonce)
}

async fn run_receiver(socket: Arc<UdpSocket>, cipher: Aes256Gcm, nonce: Nonce<U12>) {
    let mut buf = [0u8; BUFFER_SIZE];

    loop {
        if let Ok((len, _addr)) = socket.recv_from(&mut buf).await {
            let message = buf[..len].to_vec();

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
    send_address: String,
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
            let _ = socket.send_to(&encrypted, &send_address).await;
        }
    }
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let args = Args::parse();

    let listen_addr = args
        .listen_address
        .as_deref()
        .unwrap_or(DEFAULT_LISTEN_ADDR);
    let send_addr = args
        .send_address
        .clone()
        .unwrap_or_else(|| DEFAULT_SEND_ADDR.to_string());

    let socket = Arc::new(
        UdpSocket::bind(listen_addr.parse::<SocketAddr>().unwrap())
            .await?,
    );

    let (cipher, nonce) = setup_cipher();

    // Spawn receiver task
    let recv_socket = socket.clone();
    let recv_cipher = cipher.clone();
    let recv_nonce = nonce.clone();
    tokio::spawn(async move {
        run_receiver(recv_socket, recv_cipher, recv_nonce).await;
    });

    // Run sender in main task
    let send_cipher = cipher.clone();
    run_sender(socket, send_cipher, nonce, send_addr).await
}
