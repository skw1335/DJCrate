use std::path::PathBuf;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let api_key = std::env::var("ACOUSTID_API_KEY")
        .expect("ACOUSTID_API_KEY not set — add it to .env or export it");

    let files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();

    if files.is_empty() {
        eprintln!("usage: identify <file> [file...]");
        std::process::exit(1);
    }

    for path in &files {
        println!("\n{}", path.display());
        println!("{}", "─".repeat(60));

        match song_validation::identify(path, &api_key).await {
            Err(e) => eprintln!("  error: {e}"),
            Ok(matches) if matches.is_empty() => println!("  no match found"),
            Ok(matches) => {
                for (i, m) in matches.iter().take(3).enumerate() {
                    println!(
                        "  #{} [{:.0}%]  {} — {}  (mbid: {})",
                        i + 1,
                        m.score * 100.0,
                        m.artist,
                        m.title,
                        m.musicbrainz_id,
                    );
                }
            }
        }
    }
}
