//! CP09q: the side-chain input of a hosted effect. The Ducker fixture (our own code) turns its main input down to 10 % while
//! the key on its auxiliary input bus is louder than 0.05, and counts blocks that came with / without a key bus. Proves the
//! host's bus negotiation, activation and key delivery against our reading of the interface, not any third-party plug-in.
mod common;
use common::*;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, Transport};

fn ducker(f: &Fixture, sidechain: bool) -> Instance {
    let mut i = Instance::create(&f.module, &f.cid("YamAar Test Ducker")).unwrap();
    i.set_sidechain(sidechain);
    i.prepare(&settings()).unwrap();
    i
}

fn run(i: &mut Instance, input: &[f32], key: &[&[f32]]) -> Vec<f32> {
    let ins: Vec<&[f32]> = vec![input, input];
    let (mut l, mut r) = (vec![9.0f32; input.len()], vec![9.0f32; input.len()]);
    let mut outs: Vec<&mut [f32]> = vec![l.as_mut_slice(), r.as_mut_slice()];
    i.process_with_key(
        &mut Block {
            input: &ins,
            output: &mut outs,
            transport: Transport::default(),
        },
        &[],
        key,
    )
    .unwrap();
    assert_eq!(l, r);
    l
}

#[test]
fn the_key_bus_is_found_activated_and_the_plugin_ducks_on_it() {
    let f = Fixture::new("sc_duck");
    let mut i = ducker(&f, true);
    let p = i.prepared().unwrap().clone();
    assert_eq!(p.inputs.len(), 2, "main + auxiliary input");
    assert!(p.inputs[0].main && !p.inputs[1].main);
    assert_eq!(p.inputs[1].name, "Sidechain");
    assert!(p.inputs[1].active, "the key bus was activated");
    assert_eq!((p.key_channels(), p.key_bus()), (2, Some(1)));
    let x = vec![0.5f32; 64];
    let loud = vec![0.8f32; 64];
    let quiet = vec![0.01f32; 64];
    let silent = vec![0.0f32; 64];
    // a loud key ducks to 10 %: exact arithmetic, depth 1
    assert!(run(&mut i, &x, &[&loud, &loud])
        .iter()
        .all(|v| (*v - 0.05).abs() < 1e-6));
    // a quiet key and a silent key leave the input alone; a mono key is spread over both key channels
    assert!(run(&mut i, &x, &[&quiet, &quiet]).iter().all(|v| *v == 0.5));
    assert!(run(&mut i, &x, &[&silent, &silent])
        .iter()
        .all(|v| *v == 0.5));
    assert!(run(&mut i, &x, &[&loud])
        .iter()
        .all(|v| (*v - 0.05).abs() < 1e-6));
    // an empty key (the caller has none) is a silent key bus, not a stale one
    assert!(run(&mut i, &x, &[]).iter().all(|v| *v == 0.5));
    assert_eq!(f.counter(KEY_BLOCKS), 5);
    assert_eq!(f.counter(NO_KEY_BLOCKS), 0);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn without_a_request_the_key_bus_stays_off_and_a_key_given_is_ignored() {
    let f = Fixture::new("sc_off");
    let mut i = ducker(&f, false);
    let p = i.prepared().unwrap().clone();
    assert_eq!(p.inputs.len(), 2);
    assert!(!p.inputs[1].active);
    assert_eq!((p.key_channels(), p.key_bus()), (0, None));
    let x = vec![0.5f32; 32];
    let loud = vec![0.8f32; 32];
    // negative control: the same loud key does nothing when the bus was never activated
    assert!(run(&mut i, &x, &[&loud, &loud]).iter().all(|v| *v == 0.5));
    assert_eq!(f.counter(KEY_BLOCKS), 0);
    assert_eq!(f.counter(NO_KEY_BLOCKS), 1);
}

#[test]
fn an_effect_without_a_key_input_ignores_the_request() {
    let f = Fixture::new("sc_none");
    let mut i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    i.set_sidechain(true);
    i.prepare(&settings()).unwrap();
    let p = i.prepared().unwrap();
    assert_eq!((p.key_channels(), p.key_bus()), (0, None));
    assert_eq!(p.inputs.len(), 1);
}

#[test]
fn a_key_of_the_wrong_length_is_refused_and_the_block_is_silence() {
    let f = Fixture::new("sc_len");
    let mut i = ducker(&f, true);
    let x = vec![0.5f32; 64];
    let short = vec![0.8f32; 10];
    let ins: Vec<&[f32]> = vec![&x, &x];
    let (mut l, mut r) = (vec![9.0f32; 64], vec![9.0f32; 64]);
    let mut outs: Vec<&mut [f32]> = vec![l.as_mut_slice(), r.as_mut_slice()];
    let e = i.process_with_key(
        &mut Block {
            input: &ins,
            output: &mut outs,
            transport: Transport::default(),
        },
        &[],
        &[&short, &short],
    );
    assert!(e.is_err());
    assert!(l.iter().all(|v| *v == 0.0), "a refused block is silence");
}
