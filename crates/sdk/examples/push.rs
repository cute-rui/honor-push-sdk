//! Backend example. Provision writes a credential to stdout for the caller to protect.
use honor_push_sdk::{Client, Message};
use std::env;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let origin = env::var("PUSH_ORIGIN").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let client = Client::new(&origin, env::var("PUSH_API_KEY")?)?;
    let mut args = env::args().skip(1);
    let action = args.next().ok_or("expected provision/notify/data/revoke")?;
    let id = args.next().ok_or("expected device ID")?;
    let message = match action.as_str() {
        "provision" => {
            println!("{}", client.provision(&id).await?.credential);
            return Ok(());
        }
        "revoke" => return Ok(client.revoke(&id).await?),
        "notify" => Message::notification(
            args.next().ok_or("expected title")?,
            args.next().ok_or("expected body")?,
        ),
        "data" => Message::data(args.next().ok_or("expected data")?),
        _ => return Err("unknown command".into()),
    };
    let receipt = client.send(&id, message).await?;
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}
