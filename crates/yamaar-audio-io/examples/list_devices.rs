//! Prints what the platform audio back-end reports: output devices, input devices and, for each output device, the
//! sample rates and buffer sizes it accepts. `cargo run -p yamaar-audio-io --example list_devices`
fn main() {
    let b = match yamaar_audio_io::default_backend() {
        Ok(b) => b,
        Err(e) => return println!("no back-end: {e}"),
    };
    println!("back-end: {}", b.name());
    match b.list_devices() {
        Ok(d) => {
            println!("outputs: {}", d.len());
            for x in d {
                let caps = b.capabilities(Some(&x.id));
                println!(
                    "  {} [{}] default={} caps={:?}",
                    x.name, x.id, x.is_default, caps
                );
            }
        }
        Err(e) => println!("outputs: error {e}"),
    }
    match b.list_inputs() {
        Ok(d) => {
            println!("inputs: {}", d.len());
            for x in d {
                println!("  {} [{}]", x.name, x.id);
            }
        }
        Err(e) => println!("inputs: error {e}"),
    }
}
