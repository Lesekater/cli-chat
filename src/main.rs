use clap::Parser;
use std::io::{stdin,stdout,Write};
use tokio::net::UdpSocket;
use std::{io, net::SocketAddr, sync::Arc};
use aes_gcm::{Aes256Gcm, Key, Nonce, KeyInit};
use aes_gcm::aead::Aead;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Address to connect to
    adress: Option<String>,

    #[clap(short, long, action)]
    listen_address: Option<String>
}

#[tokio::main]async fn main() -> io::Result<()> {
    let args = Args::parse();

    let addr = args.listen_address.unwrap_or_else(|| "127.0.0.1:4242".into());

    let sock = UdpSocket::bind(addr.parse::<SocketAddr>().unwrap()).await?;
    let r = Arc::new(sock);
    let s = r.clone();

    let mut key = "testkey123456".as_bytes().to_vec();
    key.resize(32, 0);

    let mut nonce_bytes = "".as_bytes().to_vec();
    nonce_bytes.resize(12, 0);

    let nonce = Nonce::clone_from_slice(&nonce_bytes);
    let recv_nonce = nonce.clone();

    // Initialize cipher
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));

    tokio::spawn(async move {
        let mut buf = [0; 1024];

        loop {
            let (len, _addr) = r.recv_from(&mut buf).await.unwrap();

            let message = buf[..len].to_vec();

            let decrypted = match cipher.clone().decrypt(&recv_nonce, message.as_ref()) {
                Ok(data) => data,
                Err(err) => {
                    eprintln!("Failed to decrypt message: {}", err);
                    continue;
                }
            };

            println!("{}", String::from_utf8_lossy(&decrypted));
        }
    });

    let send_cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));

    loop {
        // Read from stdin
        let mut input = String::new();
        print!("> ");
        stdout().flush()?;
        stdin().read_line(&mut input)?;
        let input = input.trim();

        if input.is_empty() { continue }

        let encrypted_input = send_cipher.clone().encrypt(&nonce, input.as_bytes()).unwrap();

        let addr = args.adress.clone().unwrap_or_else(|| "127.0.0.1:4242".into());
        let _ = s.send_to(&encrypted_input, addr).await;
    }
}
