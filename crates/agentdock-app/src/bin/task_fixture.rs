use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("claude 2.1.0-fixture");
        return;
    }
    if args.join(" ").contains("FIXTURE_FAIL") {
        println!("fixture requested failure");
        std::process::exit(2);
    }

    let prompt = args.last().cloned().unwrap_or_default();
    let barrier_dir = prompt
        .lines()
        .find_map(|line| line.strip_prefix("Fixture barrier directory: ").map(str::trim));
    let marker = prompt
        .lines()
        .find_map(|line| line.strip_prefix("Marker: ").map(str::trim));
    if let (Some(directory), Some(marker)) = (barrier_dir, marker) {
        let directory = PathBuf::from(directory);
        let _ = fs::create_dir_all(&directory);
        let marker_file = directory.join(format!("{marker}.started"));
        let _ = fs::write(&marker_file, "started");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let started = fs::read_dir(&directory)
                .map(|entries| {
                    entries
                        .flatten()
                        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "started"))
                        .count()
                })
                .unwrap_or(0);
            if started >= 2 {
                break;
            }
            if Instant::now() >= deadline {
                println!("fixture barrier timeout: only {started} task(s) started");
                std::process::exit(4);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    println!("fixture completed marker={}", marker.unwrap_or("none"));
    println!("fixture args: {}", args.join(" | "));
}
