//! CP09b step 5: saving and restoring plug-in state, and how it is recorded in a project. Against the fixture plug-in (our own
//! code); the state container and the project record are this program's own format.
mod common;
use common::*;
use yamaar_model::{Effect, EffectKind, Project, Track};
use yamaar_plugin_host::project_ref::{HostedPluginRef, StateRead};
use yamaar_plugin_host::state::PluginState;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, Transport};

const GAIN: u32 = 100;
const BYPASS: u32 = 101;

fn create(f: &Fixture, name: &str) -> Instance {
    let mut i = Instance::create(&f.module, &f.cid(name)).unwrap();
    i.prepare(&settings()).unwrap();
    i
}

fn block(i: &mut Instance, x: f32) -> f32 {
    let input = vec![x; 64];
    let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
    i.process(&mut Block {
        input: &[&input, &input],
        output: &mut outs,
        transport: Transport::default(),
    })
    .unwrap();
    l[63]
}

/// Sets the Gain plug-in's gain (normalised) and applies it by processing a block.
fn set_gain(i: &mut Instance, norm: f64) {
    i.set_normalized(GAIN, norm).unwrap();
    block(i, 0.0);
}

#[test]
fn state_saved_from_one_instance_restores_gain_bypass_and_controller_in_another() {
    let f = Fixture::new("st_roundtrip");
    let mut a = create(&f, "YamAar Test Gain");
    set_gain(&mut a, 0.75); // plain 1.5
    a.set_normalized(BYPASS, 0.0).unwrap();
    f.slot(Some(42));
    let saved = a.save_state().unwrap();
    assert_eq!(saved.class_id, *a.class_id());
    assert_eq!(saved.component.len(), 10);
    assert_eq!(saved.controller.as_ref().unwrap().len(), 5);

    let mut b = create(&f, "YamAar Test Gain");
    assert_eq!(
        block(&mut b, 1.0),
        0.5,
        "a new instance starts at the default"
    );
    f.slot(Some(0));
    b.load_state(&saved).unwrap();
    assert_eq!(
        block(&mut b, 1.0),
        1.5,
        "the processor has the restored gain"
    );
    assert_eq!(b.get_normalized(GAIN), Some(0.75), "the controller follows");
    assert_eq!(f.slot(None), 42, "the controller's own state was restored");
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn bypass_state_and_a_pending_older_value_do_not_leak_through_a_load() {
    let f = Fixture::new("st_bypass");
    let mut a = create(&f, "YamAar Test Gain");
    a.set_normalized(BYPASS, 1.0).unwrap();
    block(&mut a, 0.0);
    let saved = a.save_state().unwrap();
    let mut b = create(&f, "YamAar Test Gain");
    b.set_normalized(GAIN, 1.0).unwrap(); // posted, not yet processed
    b.load_state(&saved).unwrap();
    assert_eq!(
        block(&mut b, 0.8),
        0.8,
        "bypassed: the loaded state wins over the pending value"
    );
    assert_eq!(b.get_normalized(BYPASS), Some(1.0));
}

#[test]
fn plugins_without_state_give_an_empty_one_and_load_it_back() {
    let f = Fixture::new("st_none");
    for name in ["YamAar Test Latency", "YamAar Test Synth"] {
        let mut i = create(&f, name);
        let s = i.save_state().unwrap();
        assert!(s.component.is_empty(), "{name}");
        i.load_state(&s).unwrap();
    }
}

#[test]
fn state_of_another_class_is_refused() {
    let f = Fixture::new("st_foreign_class");
    let mut gain = create(&f, "YamAar Test Gain");
    let mut lat = create(&f, "YamAar Test Latency");
    let s = gain.save_state().unwrap();
    let err = lat.load_state(&s).unwrap_err();
    assert!(err.contains("different plug-in"), "{err}");
    // the Latency plug-in is untouched and still works
    block(&mut lat, 0.0);
}

#[test]
fn a_state_the_plugin_rejects_is_an_error_naming_the_step() {
    let f = Fixture::new("st_rejected");
    let mut i = create(&f, "YamAar Test Gain");
    let good = i.save_state().unwrap();
    let cases: [(&str, PluginState); 5] = [
        (
            "short",
            PluginState {
                component: vec![1, 2, 3],
                ..good.clone()
            },
        ),
        (
            "trailing",
            PluginState {
                component: [good.component.clone(), vec![0]].concat(),
                ..good.clone()
            },
        ),
        (
            "version",
            PluginState {
                component: [vec![9], good.component[1..].to_vec()].concat(),
                ..good.clone()
            },
        ),
        (
            "range",
            PluginState {
                component: [vec![1], 7.5f64.to_le_bytes().to_vec(), vec![0]].concat(),
                ..good.clone()
            },
        ),
        (
            "nan",
            PluginState {
                component: [vec![1], f64::NAN.to_le_bytes().to_vec(), vec![0]].concat(),
                ..good.clone()
            },
        ),
    ];
    for (what, s) in cases {
        let e = i.load_state(&s).unwrap_err();
        assert!(e.contains("component setState"), "{what}: {e}");
    }
    let bad_ctrl = PluginState {
        controller: Some(vec![1, 0]),
        ..good.clone()
    };
    assert!(i
        .load_state(&bad_ctrl)
        .unwrap_err()
        .contains("controller setState"));
    // after all the refusals the plug-in still processes and a good state still loads
    i.load_state(&good).unwrap();
    assert_eq!(block(&mut i, 1.0), 0.5);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn damaged_containers_never_reach_the_plugin() {
    let f = Fixture::new("st_damaged");
    let mut i = create(&f, "YamAar Test Gain");
    set_gain(&mut i, 0.5);
    let bytes = i.save_state().unwrap().to_bytes();
    for k in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[k] ^= 0x01;
        assert!(PluginState::from_bytes(&bad).is_err(), "byte {k}");
    }
    assert_eq!(
        block(&mut i, 1.0),
        1.0,
        "the plug-in kept its value (nothing was loaded)"
    );
}

fn project_with(plugin: &HostedPluginRef) -> Project {
    let mut p = Project::new("p1", "State test");
    let mut t = Track::new(1, "Track", yamaar_model::TrackKind::Audio);
    let mut e = Effect::new(7, EffectKind::Plugin, vec![]);
    plugin.write(&mut e.raw);
    t.effects.push(e);
    p.tracks.push(t);
    p
}

#[test]
fn project_round_trip_keeps_identity_and_state_and_restores_the_plugin() {
    let f = Fixture::new("st_project");
    let mut a = create(&f, "YamAar Test Gain");
    set_gain(&mut a, 0.6);
    let mut rec = HostedPluginRef::new("YamAar Test Gain", a.class_id(), "YamAar Test", false);
    rec.set_state(&a.save_state().unwrap());
    let text = yamaar_project::write_project_string(&project_with(&rec));

    let back = yamaar_project::read_project_str(&text).unwrap();
    let eff = &back.tracks[0].effects[0];
    assert_eq!(eff.kind, EffectKind::Plugin);
    let got = HostedPluginRef::read(&eff.raw).unwrap();
    assert_eq!(got, rec);
    assert_eq!(got.class_id(), Some(*a.class_id()));
    assert!(matches!(got.read_state(), StateRead::Ours(_)));
    // saving again does not change a byte
    assert_eq!(yamaar_project::write_project_string(&back), text);

    let StateRead::Ours(state) = got.read_state() else {
        unreachable!()
    };
    let mut b = create(&f, "YamAar Test Gain");
    assert_eq!(b.class_id(), &got.class_id().unwrap());
    b.load_state(&state).unwrap();
    assert_eq!(block(&mut b, 1.0), 1.2);
}

#[test]
fn a_state_written_by_the_original_program_is_kept_untouched_but_not_applied() {
    // JUCE's blob is some other byte string; here a stand-in. The project keeps it exactly.
    let juce_like =
        yamaar_plugin_host::base64::encode(b"\x01\x00\x00\x00VC2!some juce wrapper bytes");
    let mut rec = HostedPluginRef::new("Some Synth", b"0123456789abcdef", "Maker", true);
    rec.state = juce_like.clone();
    let text = yamaar_project::write_project_string(&project_with(&rec));
    let back = yamaar_project::read_project_str(&text).unwrap();
    let got = HostedPluginRef::read(&back.tracks[0].effects[0].raw).unwrap();
    assert_eq!(got.state, juce_like);
    assert_eq!(got.read_state(), StateRead::Foreign);
    assert_eq!(yamaar_project::write_project_string(&back), text);
}

#[test]
fn projects_without_a_plugin_effect_are_unchanged() {
    let p = Project::new("p1", "Plain");
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(yamaar_project::write_project_string(&back), text);
    assert!(HostedPluginRef::read(&yamaar_core::Obj::new()).is_none());
}
