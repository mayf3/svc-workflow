#[tokio::main]
async fn main() {
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        if flag != "--isolated-pg16" || args.next().is_some() {
            std::process::exit(2);
        }
    }
    // The sole entrypoint. No dotenv, DSN, credential arguments or mutable web listener.
    std::panic::set_hook(Box::new(|info| {
        let line = info.location().map_or(0, |l| l.line());
        let file = info
            .location()
            .and_then(|l| l.file().rsplit('/').next())
            .unwrap_or("unknown")
            .trim_end_matches(".rs");
        eprintln!("wti: isolated service stopped {file}:{line}")
    }));
    if tokio_rustls::rustls::crypto::ring::default_provider()
        .install_default()
        .is_err()
    {
        eprintln!("wti: TLS provider not isolated");
        std::process::exit(1);
    }
    if svc_workflow::wti::run().await.is_err() {
        eprintln!("wti: controlled run interrupted");
        std::process::exit(1);
    }
}
