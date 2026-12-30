use crate::raw::*;
use yamaar_core::{Obj, Value};

/// Effect kinds that exist in the project format ("eq", "compressor", ... as written in files).
#[derive(Clone, Debug, PartialEq)]
pub enum EffectKind {
    Equalizer,
    Compressor,
    Reverb,
    Delay,
    Tune,
    Limiter,
    Gate,
    Saturator,
    Crusher,
    Filter,
    Chorus,
    Flanger,
    Phaser,
    Tremolo,
    Utility,
    Synth,
    Plugin,
    /// A kind this build does not know; the effect is preserved but never processed.
    Other(String),
}

impl EffectKind {
    pub fn from_tag(s: &str) -> EffectKind {
        match s {
            "eq" => EffectKind::Equalizer,
            "compressor" => EffectKind::Compressor,
            "reverb" => EffectKind::Reverb,
            "delay" => EffectKind::Delay,
            "tune" => EffectKind::Tune,
            "limiter" => EffectKind::Limiter,
            "gate" => EffectKind::Gate,
            "saturator" => EffectKind::Saturator,
            "crusher" => EffectKind::Crusher,
            "filter" => EffectKind::Filter,
            "chorus" => EffectKind::Chorus,
            "flanger" => EffectKind::Flanger,
            "phaser" => EffectKind::Phaser,
            "tremolo" => EffectKind::Tremolo,
            "utility" => EffectKind::Utility,
            "synth" => EffectKind::Synth,
            "plugin" => EffectKind::Plugin,
            other => EffectKind::Other(other.to_string()),
        }
    }
    pub fn tag(&self) -> &str {
        match self {
            EffectKind::Equalizer => "eq",
            EffectKind::Compressor => "compressor",
            EffectKind::Reverb => "reverb",
            EffectKind::Delay => "delay",
            EffectKind::Tune => "tune",
            EffectKind::Limiter => "limiter",
            EffectKind::Gate => "gate",
            EffectKind::Saturator => "saturator",
            EffectKind::Crusher => "crusher",
            EffectKind::Filter => "filter",
            EffectKind::Chorus => "chorus",
            EffectKind::Flanger => "flanger",
            EffectKind::Phaser => "phaser",
            EffectKind::Tremolo => "tremolo",
            EffectKind::Utility => "utility",
            EffectKind::Synth => "synth",
            EffectKind::Plugin => "plugin",
            EffectKind::Other(s) => s,
        }
    }
}

/// One insert effect on a track. Parameters are normalised 0..1 exactly as stored in the file.
/// Plug-in state, automation and sidechain data stay in `raw` untouched.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub id: i64,
    pub kind: EffectKind,
    pub name: String,
    pub enabled: bool,
    pub bypassed: bool,
    pub params: Vec<f64>,
    pub raw: Obj,
}

impl Effect {
    /// The track whose signal this effect listens to as its side-chain key (`raw.sidechain = {enabled, track}`): `None` when
    /// there is none, it is switched off, or the track id is negative. The same record serves the compressor and a hosted plug-in.
    pub fn sidechain_source(&self) -> Option<i64> {
        let o = self.raw.get("sidechain").and_then(|v| v.as_obj())?;
        if !o.get("enabled").is_none_or(|v| v.as_bool().unwrap_or(true)) {
            return None;
        }
        o.get("track")
            .map(|v| v.f64_or(-1.0) as i64)
            .filter(|id| *id >= 0)
    }

    pub fn new(id: i64, kind: EffectKind, params: Vec<f64>) -> Effect {
        Effect {
            id,
            name: kind.tag().to_string(),
            kind,
            enabled: true,
            bypassed: false,
            params,
            raw: Obj::new(),
        }
    }
    pub fn from_value(v: &Value) -> Option<Effect> {
        let o = v.as_obj()?;
        let params = match o.get("params") {
            Some(Value::Arr(a)) => a.iter().map(|x| x.f64_or(0.0)).collect(),
            _ => Vec::new(),
        };
        Some(Effect {
            id: get_i64(o, "id", 0),
            kind: EffectKind::from_tag(&get_str(o, "kind", "")),
            name: get_str(o, "name", ""),
            enabled: get_bool(o, "enabled", true),
            bypassed: get_bool(o, "bypassed", false),
            params,
            raw: o.clone(),
        })
    }
    pub fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.str("kind", self.kind.tag(), "");
            p.str("name", &self.name, "");
            p.bool("enabled", self.enabled, true);
            p.bool("bypassed", self.bypassed, false);
            let unchanged = matches!(p.o.get("params"), Some(Value::Arr(a))
                if a.len() == self.params.len() && a.iter().zip(&self.params).all(|(x, y)| x.f64_or(0.0) == *y));
            if !unchanged {
                p.value(
                    "params",
                    Value::Arr(self.params.iter().map(|x| Value::Num(*x)).collect()),
                );
            }
        }
        Value::Obj(o)
    }
    /// True when the effect takes part in processing.
    pub fn active(&self) -> bool {
        self.enabled && !self.bypassed
    }
}
