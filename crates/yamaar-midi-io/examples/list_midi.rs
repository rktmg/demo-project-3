//! Prints what the operating system reports. Run on a machine with a MIDI device to check discovery by hand.
fn main() {
    let b = yamaar_midi_io::default_backend();
    println!("back-end: {}", b.name());
    for (title, list) in [("inputs", b.list_inputs()), ("outputs", b.list_outputs())] {
        match list {
            Ok(l) if l.is_empty() => println!("{title}: none found"),
            Ok(l) => l
                .iter()
                .for_each(|p| println!("{title}: {} [{}]", p.name, p.id)),
            Err(e) => println!("{title}: error: {e}"),
        }
    }
}
