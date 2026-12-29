//! Registers Nova with one real service and gives the address of its Allow page. Nobody signs in and nothing is allowed:
//! the way back closes when this ends. By hand and with the owner's yes only, through
//! `docs/proof/raw/connections/allow.py`, because the service keeps the registration.

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let service = std::env::args().nth(1).expect("the address of a service");
    match nova_mcp::sign_in::begin(&service, false, None).await {
        Ok((visit, _)) => println!("{}", visit.0),
        Err(why) => {
            eprintln!("{} ({})", why.says, why.step);
            std::process::exit(1);
        }
    }
}
