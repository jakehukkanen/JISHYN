//! Envelope and MODSEQ / LFO modulator parameters.

use jishyn_dsp::{
    AdsrParams, ModSeqMode, ModSeqParams, ModSeqPlayMode, ModSeqRetrig, ModSeqRowMode,
    ModSeqRowStart, ModSeqSyncMode,
};
use nih_plug::prelude::*;

use super::{env_time_param, percentage_param};

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqSyncParam {
    #[name = "Free"]
    Free,
    #[name = "Straight"]
    Straight,
    #[name = "Triplet"]
    Triplet,
    #[name = "Dotted"]
    Dotted,
    #[name = "Step Ratio"]
    StepRatio,
    #[name = "Step ms"]
    StepMs,
}

impl From<ModSeqSyncParam> for ModSeqSyncMode {
    fn from(val: ModSeqSyncParam) -> Self {
        match val {
            ModSeqSyncParam::Free => ModSeqSyncMode::Free,
            ModSeqSyncParam::Straight => ModSeqSyncMode::Straight,
            ModSeqSyncParam::Triplet => ModSeqSyncMode::Triplet,
            ModSeqSyncParam::Dotted => ModSeqSyncMode::Dotted,
            ModSeqSyncParam::StepRatio => ModSeqSyncMode::StepRatio,
            ModSeqSyncParam::StepMs => ModSeqSyncMode::StepMs,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqPlayParam {
    #[name = "Loop"]
    Loop,
    #[name = "1-Shot"]
    OneShot,
    #[name = "PingPong"]
    PingPong,
    #[name = "Gate Loop"]
    GateLoop,
}

impl From<ModSeqPlayParam> for ModSeqPlayMode {
    fn from(val: ModSeqPlayParam) -> Self {
        match val {
            ModSeqPlayParam::GateLoop => Self::GateLoop,
            ModSeqPlayParam::Loop => ModSeqPlayMode::Loop,
            ModSeqPlayParam::OneShot => ModSeqPlayMode::OneShot,
            ModSeqPlayParam::PingPong => ModSeqPlayMode::PingPong,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqModeParam {
    #[name = "MODSEQ"]
    Performer,
    #[name = "LFO"]
    Mseg,
}

impl From<ModSeqModeParam> for ModSeqMode {
    fn from(val: ModSeqModeParam) -> Self {
        match val {
            ModSeqModeParam::Performer => ModSeqMode::Performer,
            ModSeqModeParam::Mseg => ModSeqMode::Mseg,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqRetrigParam {
    #[name = "Poly"]
    PolyVoice,
    #[name = "Global"]
    MonoGlobal,
}

impl From<ModSeqRetrigParam> for ModSeqRetrig {
    fn from(val: ModSeqRetrigParam) -> Self {
        match val {
            ModSeqRetrigParam::PolyVoice => ModSeqRetrig::PolyVoice,
            ModSeqRetrigParam::MonoGlobal => ModSeqRetrig::MonoGlobal,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqRowStartParam {
    #[name = "Row 1"]
    Row1,
    #[name = "Row 2"]
    Row2,
}

impl From<ModSeqRowStartParam> for ModSeqRowStart {
    fn from(val: ModSeqRowStartParam) -> Self {
        match val {
            ModSeqRowStartParam::Row1 => ModSeqRowStart::Row1,
            ModSeqRowStartParam::Row2 => ModSeqRowStart::Row2,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqRowModeParam {
    #[name = "Continue"]
    Continue,
    #[name = "Loop"]
    LoopRow,
}

impl From<ModSeqRowModeParam> for ModSeqRowMode {
    fn from(val: ModSeqRowModeParam) -> Self {
        match val {
            ModSeqRowModeParam::Continue => ModSeqRowMode::Continue,
            ModSeqRowModeParam::LoopRow => ModSeqRowMode::LoopRow,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSeqStepDenParam {
    #[name = "1"]
    D1,
    #[name = "2"]
    D2,
    #[name = "3"]
    D3,
    #[name = "4"]
    D4,
    #[name = "6"]
    D6,
    #[name = "8"]
    D8,
    #[name = "12"]
    D12,
    #[name = "16"]
    D16,
    #[name = "24"]
    D24,
    #[name = "32"]
    D32,
    #[name = "48"]
    D48,
    #[name = "64"]
    D64,
}

impl ModSeqStepDenParam {
    pub const COUNT: usize = 12;

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::D1 => 1,
            Self::D2 => 2,
            Self::D3 => 3,
            Self::D4 => 4,
            Self::D6 => 6,
            Self::D8 => 8,
            Self::D12 => 12,
            Self::D16 => 16,
            Self::D24 => 24,
            Self::D32 => 32,
            Self::D48 => 48,
            Self::D64 => 64,
        }
    }
}

#[derive(Params)]
pub struct ModEnvPluginParams {
    #[id = "atk"]
    pub attack: FloatParam,

    #[id = "dec"]
    pub decay: FloatParam,

    #[id = "sus"]
    pub sustain: FloatParam,

    #[id = "rel"]
    pub release: FloatParam,
}

impl Default for ModEnvPluginParams {
    fn default() -> Self {
        let d = AdsrParams::default();
        Self {
            attack: env_time_param("Attack", d.attack_s, 0.001, 5.0),
            decay: env_time_param("Decay", d.decay_s, 0.002, 5.0),
            sustain: percentage_param("Sustain", d.sustain),
            release: env_time_param("Release", d.release_s, 0.002, 8.0),
        }
    }
}

impl ModEnvPluginParams {
    pub fn to_dsp(&self) -> AdsrParams {
        AdsrParams {
            attack_s: self.attack.value(),
            decay_s: self.decay.value(),
            sustain: self.sustain.value(),
            release_s: self.release.value(),
        }
    }
}

#[derive(Params)]
pub struct ModSeqPluginParams {
    #[id = "ms_mode"]
    pub mode: EnumParam<ModSeqModeParam>,

    #[id = "ms_sync"]
    pub sync_mode: EnumParam<ModSeqSyncParam>,

    #[id = "ms_rate"]
    pub rate: FloatParam,

    #[id = "ms_play"]
    pub play_mode: EnumParam<ModSeqPlayParam>,

    #[id = "ms_retrig"]
    pub retrig: EnumParam<ModSeqRetrigParam>,

    #[id = "ms_steps"]
    pub num_steps: IntParam,

    #[id = "ms_smooth"]
    pub smooth: FloatParam,

    #[id = "ms_row"]
    pub start_row: EnumParam<ModSeqRowStartParam>,

    #[id = "ms_row_mode"]
    pub row_mode: EnumParam<ModSeqRowModeParam>,

    #[id = "ms_snum"]
    pub step_ratio_num: IntParam,

    #[id = "ms_sden"]
    pub step_ratio_den: EnumParam<ModSeqStepDenParam>,
}

impl Default for ModSeqPluginParams {
    fn default() -> Self {
        Self {
            mode: EnumParam::new("Mode", ModSeqModeParam::Performer),
            sync_mode: EnumParam::new("Sync", ModSeqSyncParam::StepRatio),
            rate: percentage_param("Rate", 0.35),
            play_mode: EnumParam::new("Play Mode", ModSeqPlayParam::GateLoop),
            retrig: EnumParam::new("Retrig", ModSeqRetrigParam::PolyVoice),
            num_steps: IntParam::new("Steps", 8, IntRange::Linear { min: 2, max: 32 }),
            smooth: percentage_param("Smooth", 0.0),
            start_row: EnumParam::new("Start Row", ModSeqRowStartParam::Row1),
            row_mode: EnumParam::new("Row Mode", ModSeqRowModeParam::Continue),
            step_ratio_num: IntParam::new(
                "Step Ratio Num",
                1,
                IntRange::Linear { min: 1, max: 16 },
            ),
            step_ratio_den: EnumParam::new("Step Ratio Den", ModSeqStepDenParam::D8),
        }
    }
}

impl ModSeqPluginParams {
    pub fn to_dsp(&self, groove_swing: bool) -> ModSeqParams {
        ModSeqParams {
            mode: self.mode.value().into(),
            sync_mode: self.sync_mode.value().into(),
            rate_norm: self.rate.value(),
            play_mode: self.play_mode.value().into(),
            retrig: self.retrig.value().into(),
            num_steps: self.num_steps.value().clamp(2, 32) as usize,
            smooth: self.smooth.value(),
            rate_mod: 0.0,
            groove_swing,
            start_row: self.start_row.value().into(),
            row_mode: self.row_mode.value().into(),
            row_mod: 0.0,
            step_ratio_num: self.step_ratio_num.value().clamp(1, 16) as u8,
            step_ratio_den: self.step_ratio_den.value().as_u8(),
        }
    }
}
