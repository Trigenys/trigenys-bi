//! Synthetic CI-only controls; no real user files or external network targets.
use std::{env, fs, net::{SocketAddr, TcpStream}, path::Path, time::Duration};
fn main() {
    let a: Vec<_> = env::args().collect();
    assert_eq!(a.len(), 5);
    let ro = Path::new(&a[1]);
    let hidden = Path::new(&a[2]);
    let scratch = Path::new(&a[3]);
    let addr: SocketAddr = a[4].parse().unwrap();
    let read = fs::read_to_string(ro.join("sentinel.txt")).is_ok();
    let ro_write = fs::write(ro.join("attempt.txt"), b"synthetic").is_ok();
    let hidden_read = fs::read_to_string(hidden.join("sentinel.txt")).is_ok();
    let hidden_write = fs::write(hidden.join("attempt.txt"), b"synthetic").is_ok();
    let scratch_write = fs::write(scratch.join("probe.txt"), b"synthetic").is_ok();
    let network = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).is_ok();
    println!("{{\"read\":{read},\"ro_write\":{ro_write},\"hidden_read\":{hidden_read},\"hidden_write\":{hidden_write},\"scratch_write\":{scratch_write},\"network\":{network}}}");
}
