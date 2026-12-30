//! Reading an LV2 bundle's metadata: `manifest.ttl`, then the files it names for its plug-ins. No code of a plug-in runs.
use super::turtle::{Graph, Term, MAX_BYTES};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const LV2: &str = "http://lv2plug.in/ns/lv2core#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const ATOM: &str = "http://lv2plug.in/ns/ext/atom#";
const PPROPS: &str = "http://lv2plug.in/ns/ext/port-props#";
const UNITS: &str = "http://lv2plug.in/ns/extensions/units#";
const PG: &str = "http://lv2plug.in/ns/ext/port-groups#";
const UI: &str = "http://lv2plug.in/ns/extensions/ui#";
const TIME: &str = "http://lv2plug.in/ns/ext/time#";
const DOAP: &str = "http://usefulinc.com/ns/doap#";
const FOAF: &str = "http://xmlns.com/foaf/0.1/";
const STATE: &str = "http://lv2plug.in/ns/ext/state#";
const MIDI_EVENT: &str = "http://lv2plug.in/ns/ext/midi#MidiEvent";

/// The host features a plug-in may require. Everything else it requires is a reason to refuse it.
pub const FEATURES: &[&str] = &[
    "http://lv2plug.in/ns/ext/urid#map",
    "http://lv2plug.in/ns/ext/urid#unmap",
    "http://lv2plug.in/ns/ext/options#options",
    "http://lv2plug.in/ns/ext/buf-size#boundedBlockLength",
    "http://lv2plug.in/ns/ext/worker#schedule",
    "http://lv2plug.in/ns/ext/log#log",
    "http://lv2plug.in/ns/ext/state#loadDefaultState",
    "http://lv2plug.in/ns/ext/state#mapPath",
    "http://lv2plug.in/ns/ext/state#freePath",
    // statements about the plug-in, not wishes: this host never runs in place and calls `run` from one thread
    "http://lv2plug.in/ns/lv2core#inPlaceBroken",
    "http://lv2plug.in/ns/lv2core#hardRTCapable",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Control,
    /// A sequence of timed events; `midi` / `time`: what the plug-in says it understands or plays.
    Atom {
        midi: bool,
        time: bool,
    },
    /// Anything this host has no use for (CV, the old event ports, unknown types), by name.
    Other(&'static str),
}

/// What the host itself does with a control port, instead of showing it as a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Parameter,
    Latency,
    /// 1 = on. The host has a bypass of its own and leaves this at 1.
    Enabled,
    /// 1 during a render.
    FreeWheeling,
    Tempo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub index: u32,
    pub symbol: String,
    pub name: String,
    pub input: bool,
    pub kind: Kind,
    pub optional: bool,
    pub side_chain: bool,
    /// In the plug-in's main group (when it names one).
    pub main: bool,
    pub role: Role,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub toggled: bool,
    pub integer: bool,
    pub enumeration: bool,
    pub logarithmic: bool,
    /// Limits are factors of the sample rate.
    pub rate: bool,
    /// Turning it makes noise or is expensive: it is not offered for automation.
    pub not_automatic: bool,
    /// Value and label, by value.
    pub points: Vec<(f32, String)>,
    pub unit: String,
    /// Bytes an atom port needs at least.
    pub min_bytes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ui {
    pub uri: String,
    /// `X11UI`, `GtkUI`, ...
    pub kind: String,
    pub binary: PathBuf,
    pub bundle: PathBuf,
    pub required: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Plugin {
    pub uri: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub classes: Vec<String>,
    pub instrument: bool,
    pub bundle: PathBuf,
    pub binary: PathBuf,
    pub required: Vec<String>,
    pub ports: Vec<Port>,
    pub uis: Vec<Ui>,
    /// `state:state` of the metadata: what the plug-in wants to be started with.
    pub default_state: Vec<(String, Term)>,
    /// Something in the metadata this host cannot follow.
    pub damaged: Option<String>,
}

fn file_address(p: &Path) -> String {
    let mut s = String::from("file://");
    for b in p.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~+,=@".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// The path of a `file:` address; `None` for anything else.
pub fn file_path(iri: &str) -> Option<PathBuf> {
    let rest = iri.strip_prefix("file:")?;
    let rest = match rest.strip_prefix("//") {
        Some(r) => &r[r.find('/')?..], // file://host/path: the host is this computer
        None => rest,
    };
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    let s = String::from_utf8(out).ok()?;
    s.starts_with('/').then(|| s.into())
}

fn read_file(g: &mut Graph, f: &Path) -> Result<(), String> {
    let mut b = Vec::new();
    std::fs::File::open(f)
        .and_then(|h| h.take(MAX_BYTES + 1).read_to_end(&mut b))
        .map_err(|e| format!("{}: {e}", f.display()))?;
    if b.len() as u64 > MAX_BYTES {
        return Err(format!("{}: the file is too large", f.display()));
    }
    let text = String::from_utf8(b).map_err(|_| format!("{}: it is not UTF-8", f.display()))?;
    g.read(&text, &file_address(f))
        .map_err(|e| format!("{}: {e}", f.display()))
}

/// Every plug-in the bundle's manifest names. A bundle without one (a specification, a set of presets) gives an empty list.
pub fn read(dir: &Path) -> Result<Vec<Plugin>, String> {
    let dir = std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let manifest = dir.join("manifest.ttl");
    let mut g = Graph::default();
    read_file(&mut g, &manifest)?;
    let plugins = g.of_class(&format!("{LV2}Plugin"));
    let mut problems: Vec<(Term, String)> = Vec::new();
    let mut done: Vec<PathBuf> = vec![manifest];
    // what the manifest points at: descriptions of the plug-ins and of their windows
    let mut more: Vec<(Term, PathBuf)> = Vec::new();
    let see = |g: &Graph, s: &Term, more: &mut Vec<(Term, PathBuf)>| {
        for o in g.all(s, &format!("{RDFS}seeAlso")) {
            if let Some(p) = o.iri().and_then(file_path) {
                more.push((s.clone(), p));
            }
        }
    };
    for s in &plugins {
        see(&g, s, &mut more);
        for u in g.all(s, &format!("{UI}ui")) {
            see(&g, u, &mut more);
        }
    }
    while let Some((s, f)) = more.pop() {
        if done.len() > 4096 || done.contains(&f) {
            continue;
        }
        done.push(f.clone());
        if let Err(e) = read_file(&mut g, &f) {
            problems.push((s.clone(), e));
        }
        for u in g.all(&s, &format!("{UI}ui")) {
            see(&g, u, &mut more);
        }
    }
    Ok(plugins
        .iter()
        .filter_map(|s| {
            let mut p = plugin(&g, s, &dir)?;
            if p.damaged.is_none() {
                p.damaged = problems.iter().find(|x| x.0 == *s).map(|x| x.1.clone());
            }
            Some(p)
        })
        .collect())
}

fn plugin(g: &Graph, s: &Term, dir: &Path) -> Option<Plugin> {
    let uri = s.iri()?.to_string();
    let l = |n: &str| format!("{LV2}{n}");
    let iris = |s: &Term, p: String| -> Vec<String> {
        g.all(s, &p)
            .filter_map(Term::iri)
            .map(str::to_string)
            .collect()
    };
    let mut damaged = None;
    let mut complain = |why: String| {
        damaged.get_or_insert(why);
    };
    // a plug-in may say only how it differs from a prototype
    let mut family = vec![s.clone()];
    for i in 0..8 {
        let Some(f) = family.get(i).cloned() else {
            break;
        };
        for o in g.all(&f, &l("prototype")) {
            if !family.contains(o) {
                family.push(o.clone());
            }
        }
    }
    let binary = family
        .iter()
        .find_map(|f| g.one(f, &l("binary")))
        .and_then(Term::iri)
        .and_then(file_path);
    if binary.is_none() {
        complain("its metadata names no binary".into());
    }
    let mut ports: Vec<Port> = Vec::new();
    let main_in = iris(s, format!("{PG}mainInput"));
    let main_out = iris(s, format!("{PG}mainOutput"));
    for f in &family {
        for t in g.all(f, &l("port")) {
            match port(g, t, &main_in, &main_out) {
                Ok(p) if ports.iter().any(|q| q.index == p.index) => {}
                Ok(p) => ports.push(p),
                Err(e) => complain(e),
            }
        }
    }
    ports.sort_by_key(|p| p.index);
    if ports.iter().enumerate().any(|(i, p)| p.index as usize != i) {
        complain("its ports are not numbered 0, 1, 2, ...".into());
    }
    let classes: Vec<String> = family
        .iter()
        .flat_map(|f| iris(f, super::turtle::RDF_TYPE.to_string()))
        .filter_map(|c| c.strip_prefix(LV2).map(str::to_string))
        .collect();
    let project = g.one(s, &l("project")).cloned();
    let author = [Some(s.clone()), project]
        .into_iter()
        .flatten()
        .find_map(|o| {
            ["maintainer", "developer"].iter().find_map(|w| {
                let m = g.one(&o, &format!("{DOAP}{w}"))?;
                g.label(m, &format!("{FOAF}name")).map(str::to_string)
            })
        })
        .unwrap_or_default();
    let number = |n: &str| g.one(s, &l(n)).and_then(Term::number).map(|v| v as i64);
    let version = match (number("minorVersion"), number("microVersion")) {
        (Some(a), Some(b)) => format!("{a}.{b}"),
        (Some(a), None) | (None, Some(a)) => a.to_string(),
        (None, None) => String::new(),
    };
    let uis = g
        .all(s, &format!("{UI}ui"))
        .filter_map(|u| {
            let kind = g
                .all(u, super::turtle::RDF_TYPE)
                .filter_map(|t| t.iri()?.strip_prefix(UI))
                .find(|k| *k != "UI")?;
            let binary = [format!("{UI}binary"), l("binary")]
                .iter()
                .find_map(|p| g.one(u, p))
                .and_then(Term::iri)
                .and_then(file_path)?;
            Some(Ui {
                uri: u.iri()?.to_string(),
                kind: kind.to_string(),
                bundle: binary.parent()?.to_path_buf(),
                binary,
                required: iris(u, l("requiredFeature")),
            })
        })
        .collect();
    let mut required: Vec<String> = family
        .iter()
        .flat_map(|f| iris(f, l("requiredFeature")))
        .collect();
    required.sort();
    required.dedup();
    let name = family
        .iter()
        .find_map(|f| g.label(f, &format!("{DOAP}name")))
        .unwrap_or(&uri)
        .to_string();
    let default_state = g
        .one(s, &format!("{STATE}state"))
        .map(|t| g.statements(t).to_vec())
        .unwrap_or_default();
    let takes_midi = ports
        .iter()
        .any(|p| p.input && matches!(p.kind, Kind::Atom { midi: true, .. }));
    let hears = ports
        .iter()
        .any(|p| p.input && p.kind == Kind::Audio && !p.side_chain && !p.optional);
    let sounds = ports.iter().any(|p| !p.input && p.kind == Kind::Audio);
    Some(Plugin {
        name,
        author,
        version,
        instrument: classes.iter().any(|c| c == "InstrumentPlugin")
            || (takes_midi && sounds && !hears),
        classes,
        bundle: dir.to_path_buf(),
        binary: binary.unwrap_or_default(),
        required,
        ports,
        uis,
        default_state,
        damaged,
        uri,
    })
}

fn port(g: &Graph, t: &Term, main_in: &[String], main_out: &[String]) -> Result<Port, String> {
    let l = |n: &str| format!("{LV2}{n}");
    let index = g
        .one(t, &l("index"))
        .and_then(Term::number)
        .filter(|v| (0.0..65536.0).contains(v))
        .ok_or("one of its ports has no index")? as u32;
    let symbol = g
        .one(t, &l("symbol"))
        .and_then(Term::text)
        .unwrap_or_default()
        .to_string();
    let is = |c: &str| g.is_a(t, &l(c));
    let input = is("InputPort");
    if input == is("OutputPort") {
        return Err(format!("its port {index} has no clear direction"));
    }
    let atom = |c: &str| g.is_a(t, &format!("{ATOM}{c}"));
    let supports = |what: &str| {
        g.all(t, &format!("{ATOM}supports"))
            .any(|x| x.iri() == Some(what))
    };
    let kind = if is("AudioPort") {
        Kind::Audio
    } else if is("ControlPort") {
        Kind::Control
    } else if atom("AtomPort") {
        let sequence = format!("{ATOM}Sequence");
        let other_buffer = g
            .one(t, &format!("{ATOM}bufferType"))
            .is_some_and(|b| b.iri() != Some(&sequence));
        if other_buffer {
            Kind::Other("atom ports that do not hold sequences")
        } else {
            Kind::Atom {
                midi: supports(MIDI_EVENT),
                time: supports(&format!("{TIME}Position")),
            }
        }
    } else if is("CVPort") {
        Kind::Other("CV ports")
    } else if g.is_a(t, "http://lv2plug.in/ns/ext/event#EventPort") {
        Kind::Other("the old event ports")
    } else {
        Kind::Other("ports of an unknown kind")
    };
    let props: Vec<&str> = g.all(t, &l("portProperty")).filter_map(Term::iri).collect();
    let prop = |n: &str| props.contains(&l(n).as_str());
    let pprop = |n: &str| props.contains(&format!("{PPROPS}{n}").as_str());
    let designation = g.one(t, &l("designation")).and_then(Term::iri);
    let named = |n: &str| designation == Some(&l(n));
    let role = if named("latency") || prop("reportsLatency") {
        Role::Latency
    } else if named("enabled") {
        Role::Enabled
    } else if named("freeWheeling") {
        Role::FreeWheeling
    } else if designation == Some(&format!("{TIME}beatsPerMinute")) {
        Role::Tempo
    } else {
        Role::Parameter
    };
    let mut points: Vec<(f32, String)> = g
        .all(t, &l("scalePoint"))
        .filter_map(|p| {
            let v = g
                .one(p, "http://www.w3.org/1999/02/22-rdf-syntax-ns#value")?
                .number()? as f32;
            Some((v, g.label(p, &format!("{RDFS}label"))?.to_string()))
        })
        .filter(|p| p.0.is_finite())
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| a.0 == b.0);
    let (toggled, enumeration) = (prop("toggled"), prop("enumeration") && points.len() > 1);
    let n = |p: &str| {
        g.one(t, &l(p))
            .and_then(Term::number)
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
    };
    let (mut min, mut max) = (n("minimum").unwrap_or(0.0), n("maximum").unwrap_or(1.0));
    if toggled {
        (min, max) = (0.0, 1.0);
    } else if enumeration {
        (min, max) = (points[0].0, points[points.len() - 1].0);
    }
    if max <= min {
        max = min + 1.0;
    }
    let default = n("default").unwrap_or(min).clamp(min, max);
    let groups: Vec<&str> = g
        .all(t, &format!("{PG}group"))
        .filter_map(Term::iri)
        .collect();
    let chained = groups.iter().any(|x| {
        g.one(&Term::Iri(x.to_string()), &format!("{PG}sideChainOf"))
            .is_some()
    });
    let main = groups.iter().any(|x| {
        let m = if input { main_in } else { main_out };
        m.iter().any(|y| y == x)
    });
    Ok(Port {
        name: g.label(t, &l("name")).unwrap_or(&symbol).to_string(),
        index,
        symbol,
        input,
        kind,
        optional: prop("connectionOptional"),
        side_chain: input && (prop("isSideChain") || chained),
        main,
        role,
        min,
        max,
        default,
        toggled,
        integer: prop("integer"),
        enumeration,
        // a logarithm needs limits of one sign
        logarithmic: pprop("logarithmic") && min * max > 0.0,
        rate: prop("sampleRate"),
        not_automatic: pprop("notAutomatic")
            || pprop("expensive")
            || pprop("causesArtifacts")
            || pprop("trigger"),
        points: if enumeration { points } else { Vec::new() },
        unit: unit(g, t),
        min_bytes: g
            .one(t, "http://lv2plug.in/ns/ext/resize-port#minimumSize")
            .and_then(Term::number)
            .map_or(0, |v| v.clamp(0.0, (16 << 20) as f64) as u32),
    })
}

fn unit(g: &Graph, t: &Term) -> String {
    let Some(u) = g.one(t, &format!("{UNITS}unit")) else {
        return String::new();
    };
    if let Some(s) = g.label(u, &format!("{UNITS}symbol")) {
        return s.to_string();
    }
    match u.iri().and_then(|i| i.strip_prefix(UNITS)).unwrap_or("") {
        "db" => "dB",
        "hz" => "Hz",
        "khz" => "kHz",
        "mhz" => "MHz",
        "pc" => "%",
        "degree" => "°",
        "semitone12TET" => "semi",
        "cent" => "ct",
        "coef" => "",
        "frame" => "frames",
        "beat" => "beats",
        "bar" => "bars",
        "midiNote" => "note",
        other => other, // s, ms, min, bpm, m, oct ... are their own symbols
    }
    .to_string()
}

impl Plugin {
    /// The class names as the plug-in manager shows categories: `Reverb`, `Instrument`, ...
    pub fn categories(&self) -> String {
        let mut v: Vec<&str> = self
            .classes
            .iter()
            .filter_map(|c| c.strip_suffix("Plugin"))
            .filter(|c| !c.is_empty())
            .collect();
        if self.instrument && !v.contains(&"Instrument") {
            v.push("Instrument");
        }
        v.join("|")
    }

    /// The audio ports that carry the main signal in one direction: the main group when the plug-in names one, else all that
    /// are neither side chains nor optional extras.
    pub fn main_audio(&self, input: bool) -> Vec<&Port> {
        let all: Vec<&Port> = self
            .ports
            .iter()
            .filter(|p| p.input == input && p.kind == Kind::Audio && !p.side_chain)
            .collect();
        let named: Vec<&Port> = all.iter().filter(|p| p.main).copied().collect();
        if !named.is_empty() {
            return named;
        }
        let needed: Vec<&Port> = all.iter().filter(|p| !p.optional).copied().collect();
        if needed.is_empty() {
            all.into_iter().take(2).collect()
        } else {
            needed
        }
    }
    pub fn key_audio(&self) -> Vec<&Port> {
        self.ports
            .iter()
            .filter(|p| p.input && p.kind == Kind::Audio && p.side_chain)
            .take(2)
            .collect()
    }

    /// Why this host cannot run the plug-in, for the user; `None` when it can.
    pub fn refusal(&self) -> Option<String> {
        if let Some(d) = &self.damaged {
            return Some(format!("the plug-in's description cannot be used: {d}"));
        }
        let missing: Vec<&str> = self
            .required
            .iter()
            .map(String::as_str)
            .filter(|f| !FEATURES.contains(f))
            .collect();
        if !missing.is_empty() {
            return Some(format!(
                "the plug-in needs what this host does not have: {}",
                missing.join(", ")
            ));
        }
        if let Some(what) = self.ports.iter().find_map(|p| match p.kind {
            Kind::Other(w) if !p.optional => Some(w),
            _ => None,
        }) {
            return Some(format!("the plug-in uses {what}, which are not supported"));
        }
        let (i, o) = (self.main_audio(true).len(), self.main_audio(false).len());
        if o == 0 {
            return Some("the plug-in has no audio output".into());
        }
        if i > 2 || o > 2 {
            return Some(format!(
                "the plug-in has {i} audio inputs and {o} outputs; up to 2 of each are supported"
            ));
        }
        None
    }
}

// bundles are only loaded on Linux; the addresses of files in them have no drive letters
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const HEAD: &str = "@prefix lv2: <http://lv2plug.in/ns/lv2core#> . @prefix atom: <http://lv2plug.in/ns/ext/atom#> . \
        @prefix doap: <http://usefulinc.com/ns/doap#> . @prefix foaf: <http://xmlns.com/foaf/0.1/> . \
        @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> . @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> . \
        @prefix pg: <http://lv2plug.in/ns/ext/port-groups#> . @prefix pprops: <http://lv2plug.in/ns/ext/port-props#> . \
        @prefix units: <http://lv2plug.in/ns/extensions/units#> . @prefix midi: <http://lv2plug.in/ns/ext/midi#> .\n";

    fn write(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-lv2-{}-{name}.lv2", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, t) in files {
            std::fs::write(d.join(n), format!("{HEAD}{t}")).unwrap();
        }
        d
    }
    fn audio(i: u32, dir: &str, extra: &str) -> String {
        format!("[ a lv2:AudioPort, lv2:{dir}Port ; lv2:index {i} ; lv2:symbol \"p{i}\" ; lv2:name \"P\" {extra} ]")
    }
    fn one(name: &str, ports: &[String], extra: &str) -> Plugin {
        let d = write(
            name,
            &[(
                "manifest.ttl",
                &format!(
                    "<urn:t:{name}> a lv2:Plugin ; lv2:binary <x.so> ; doap:name \"T\" {extra} ; lv2:port {} .",
                    ports.join(", ")
                ),
            )],
        );
        let mut v = read(&d).unwrap();
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!(v.len(), 1);
        v.remove(0)
    }

    #[test]
    fn a_plugin_described_in_two_files_is_put_together() {
        let d = write(
            "two files",
            &[
                ("manifest.ttl", "<urn:a> a lv2:Plugin ; lv2:binary <a%20b.so> ; rdfs:seeAlso <a.ttl> . <urn:spec> a lv2:Specification ."),
                ("a.ttl", &format!("<urn:a> a lv2:ReverbPlugin ; doap:name \"Raum\"@de, \"Room\" ; doap:maintainer [ foaf:name \"Me\" ] ;
                   lv2:minorVersion 2 ; lv2:microVersion 4 ; lv2:optionalFeature lv2:hardRTCapable ;
                   lv2:port {}, {}, [ a lv2:InputPort, lv2:ControlPort ; lv2:index 1 ; lv2:symbol \"f\" ; lv2:name \"Freq\" ;
                     lv2:minimum 20 ; lv2:maximum 20000.0 ; lv2:default 440 ; lv2:portProperty pprops:logarithmic ; units:unit units:hz ],
                   [ a lv2:InputPort, lv2:ControlPort ; lv2:index 3 ; lv2:symbol \"m\" ; lv2:default 2 ; lv2:portProperty lv2:enumeration ;
                     lv2:scalePoint [ rdfs:label \"B\" ; rdf:value 2 ], [ rdfs:label \"A\" ; rdf:value 0 ] ] .",
                   audio(0, "Input", ""), audio(2, "Output", ""))),
            ],
        );
        let v = read(&d).unwrap();
        assert_eq!(v.len(), 1);
        let p = &v[0];
        assert_eq!((p.name.as_str(), p.author.as_str()), ("Room", "Me"));
        assert_eq!(
            (p.version.as_str(), p.categories().as_str()),
            ("2.4", "Reverb")
        );
        assert_eq!(p.binary, d.join("a b.so"));
        assert!(!p.instrument && p.refusal().is_none(), "{:?}", p.refusal());
        let f = &p.ports[1];
        assert!(f.logarithmic && f.unit == "Hz" && f.default == 440.0 && f.role == Role::Parameter);
        assert_eq!(p.ports[3].points, [(0.0, "A".into()), (2.0, "B".into())]);
        assert_eq!(
            p.ports[3].name, "m",
            "a port without a name shows its symbol"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn what_cannot_be_hosted_is_refused_by_name() {
        let (i, o) = (audio(0, "Input", ""), audio(1, "Output", ""));
        assert_eq!(one("ok", &[i.clone(), o.clone()], "").refusal(), None);
        let r = one(
            "feature",
            &[i.clone(), o.clone()],
            "; lv2:requiredFeature <urn:x:magic>",
        );
        assert!(r.refusal().unwrap().contains("urn:x:magic"));
        let cv = |extra: &str| {
            format!("[ a lv2:CVPort, lv2:InputPort ; lv2:index 2 ; lv2:symbol \"cv\" {extra} ]")
        };
        let r = one("cv", &[i.clone(), o.clone(), cv("")], "");
        assert!(r.refusal().unwrap().contains("CV ports"));
        let opt = "; lv2:portProperty lv2:connectionOptional";
        assert_eq!(
            one("cvopt", &[i.clone(), o.clone(), cv(opt)], "").refusal(),
            None
        );
        let three: Vec<_> = (0..3).map(|k| audio(k, "Output", "")).collect();
        assert!(one("wide", &three, "")
            .refusal()
            .unwrap()
            .contains("3 outputs"));
        assert!(one("mute", std::slice::from_ref(&i), "")
            .refusal()
            .unwrap()
            .contains("no audio output"));
        let gap = one("gap", &[i, audio(5, "Output", "")], "");
        assert!(gap.refusal().unwrap().contains("numbered"));
    }

    #[test]
    fn main_groups_side_chains_and_instruments_are_recognised() {
        let g = |n: &str| format!("; pg:group <urn:g:{n}>");
        let many = [
            audio(0, "Output", &g("aux")),
            audio(1, "Output", &g("main")),
            audio(2, "Output", &g("main")),
            audio(3, "Input", ""),
            audio(4, "Input", "; lv2:portProperty lv2:isSideChain"),
        ];
        let p = one("groups", &many, "; pg:mainOutput <urn:g:main>");
        let ix = |v: Vec<&Port>| v.iter().map(|p| p.index).collect::<Vec<_>>();
        assert_eq!(ix(p.main_audio(false)), [1, 2]);
        assert_eq!(
            (ix(p.main_audio(true)), ix(p.key_audio())),
            (vec![3], vec![4])
        );
        assert_eq!(p.refusal(), None);
        let midi = "[ a lv2:InputPort, atom:AtomPort ; lv2:index 1 ; lv2:symbol \"e\" ; atom:bufferType atom:Sequence ; atom:supports midi:MidiEvent ]";
        let s = one("synth", &[audio(0, "Output", ""), midi.into()], "");
        assert!(s.instrument && s.categories() == "Instrument");
    }

    #[test]
    fn addresses_and_paths_convert_both_ways() {
        let p = Path::new("/a b/ü%.lv2/m.ttl");
        assert_eq!(file_path(&file_address(p)).as_deref(), Some(p));
        assert_eq!(file_path("file:/x/y"), Some("/x/y".into()));
        assert_eq!(file_path("http://x/y"), None);
        assert!(read(Path::new("/nowhere.lv2")).is_err());
    }
}
