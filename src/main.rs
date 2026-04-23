use clap::Parser;
use std::io::{self, stdin, stdout, Write};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use aes_gcm::{Aes256Gcm, Key, Nonce, KeyInit};
use aes_gcm::aead::Aead;
use typenum::U12;
use tokio::net::UdpSocket;
use tokio::time::timeout;
use local_ip_address::local_ip;
use core::net::Ipv4Addr;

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

            if message == b"connected" {
                println!("someone connected");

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

async fn find_partner(port: u16) -> Option<String> {
    let ip = local_ip();

    let ip = match ip {
        Ok(ip) => ip,
        Err(_) => {
            eprintln!("Failed to get local IP address");
            return None;
        }
    };

    // find partner on the same network
    let subnet = if ip.is_ipv4() { 
        let ipv4:Ipv4Addr = ip.to_string().parse().unwrap();
        vec![ipv4.octets()[0], ipv4.octets()[1], ipv4.octets()[2]]
    } else {
        eprintln!("IPv6 is not supported");
        return None;
    };

    let base_ip = format!("{}.{}.{}", subnet[0], subnet[1], subnet[2]);

    for i in 0..=254 {
        let candidate = format!("{}.{}:{}", base_ip, i, port);
        if candidate == ip.to_string() {
            continue;
        }
        
        // println!("Checking for partner at {}", candidate);

        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        if let Ok(_) = socket.send_to(b"connected", &candidate).await {
            println!("Found partner at {}", candidate);
            
            // check for response
            let mut buf = [0u8; BUFFER_SIZE];
            if let Ok(Ok((len, _addr))) = timeout(DISCOVERY_TIMEOUT, socket.recv_from(&mut buf)).await {
                let message = buf[..len].to_vec();
                if message == b"connected" {
                    println!("Partner at {} is active", candidate);
                    return Some(candidate);
                }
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
