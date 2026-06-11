use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::Read;
use std::time::Duration;

#[test]
fn test_pty_cmd() {
    let pty = native_pty_system();
    let pair = pty
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let cmd = CommandBuilder::new("cmd.exe");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn cmd.exe");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut buf = [0u8; 4096];
    let mut total = 0;

    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        match reader.read(&mut buf) {
            Ok(0) => {
                println!("EOF after {} bytes", total);
                break;
            }
            Ok(n) => {
                total += n;
                print!("{}", String::from_utf8_lossy(&buf[..n]));
            }
            Err(e) => {
                println!("Error: {:?}", e);
                break;
            }
        }
    }
    println!("\n--- Total bytes from cmd.exe: {} ---", total);
    assert!(total > 0, "cmd.exe should produce output");
    child.kill().ok();
}
