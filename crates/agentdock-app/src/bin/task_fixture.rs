use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--child") {
        fs::write("child.started", "started").expect("write child marker");
        thread::sleep(Duration::from_millis(1600));
        fs::write("child.escaped", "finished").expect("write child marker");
        return;
    }
    if args.iter().any(|arg| arg == "--version") {
        println!("claude 2.1.0-fixture");
        return;
    }
    if args.join(" ").contains("FIXTURE_FAIL") {
        println!("fixture requested failure");
        std::process::exit(2);
    }

    let prompt = args.last().cloned().unwrap_or_default();
    if prompt.contains("FIXTURE_TREE") {
        let status = std::process::Command::new(std::env::current_exe().expect("fixture binary"))
            .arg("--child")
            .status()
            .expect("start child");
        println!("child status: {status}");
        return;
    }
    if prompt.contains("FIXTURE_SLEEP") {
        println!("fixture waiting");
        thread::sleep(Duration::from_secs(20));
    }
    if prompt.contains("FIXTURE_OUTPUT") {
        eprintln!("AUTHORIZATION: Bearer test-do-not-display");
        println!("中文输出");
        for _ in 0..160 {
            println!("{}", "f".repeat(1024));
        }
        return;
    }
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
