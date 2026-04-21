use clap::Parser;
use std::io::{stdin,stdout,Write};
use tokio::{net::UdpSocket, sync::mpsc};
use std::{io, net::SocketAddr, sync::Arc};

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
    let (tx, mut rx) = mpsc::channel::<(Vec<u8>, SocketAddr)>(1_000);

    tokio::spawn(async move {
        let mut buf = [0; 1024];

        loop {
            let (len, _addr) = r.recv_from(&mut buf).await.unwrap();
            tx.send((buf[..len].to_vec(), _addr)).await.unwrap();
        }
    });

    tokio::spawn(async move {
        while let Some((msg, _addr)) = rx.recv().await {
            println!("{:?}", String::from_utf8_lossy(&msg));
        }
    });

    loop {
        // Read from stdin
        let mut input = String::new();
        print!("> ");
        stdout().flush()?;
        stdin().read_line(&mut input)?;
        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        let addr = args.adress.clone().unwrap_or_else(|| "127.0.0.1:4242".into());
        let _ = s.send_to(input.as_bytes(), addr).await;
    }
}