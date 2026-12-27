use super::unit;
use crate::modseq::{MAX_MSEG_NODES, MsegCurve, MsegNode, evaluate_mseg_curve};
use arc_swap::{ArcSwap, Guard};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CurveFloorDb {
    Db60,
    Db72,
    #[default]
    Db96,
}
impl CurveFloorDb {
    pub fn db(self) -> f32 {
        match self {
            Self::Db60 => -60.,
            Self::Db72 => -72.,
            Self::Db96 => -96.,
        }
    }
}
fn read_floor<'de, D: serde::Deserializer<'de>>(d: D) -> Result<CurveFloorDb, D::Error> {
    Ok(crate::serde_lenient::known_variant(d)?.unwrap_or_default())
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransferCurve {
    #[serde(deserialize_with = "read_floor")]
    pub floor: CurveFloorDb,
    pub pos: MsegCurve,
    pub neg: MsegCurve,
}
impl Default for TransferCurve {
    fn default() -> Self {
        TransferCurvePreset::Linear1to1.to_curve(CurveFloorDb::default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferCurvePreset {
    Linear1to1,
    Gentle2to1,
    Glue4to1,
    Brickwall,
    UpwardDownward,
    Gate,
    Expander,
    HardComparator,
    SoftSaturator,
}
impl TransferCurvePreset {
    pub const ALL: [Self; 9] = [
        Self::Linear1to1,
        Self::Gentle2to1,
        Self::Glue4to1,
        Self::Brickwall,
        Self::UpwardDownward,
        Self::Gate,
        Self::Expander,
        Self::HardComparator,
        Self::SoftSaturator,
    ];
    /// Compressor templates share a -12 dB threshold. Coordinates are in dB.
    pub fn to_curve(self, floor: CurveFloorDb) -> TransferCurve {
        let f = floor.db();
        let points: &[(f32, f32)] = match self {
            Self::Linear1to1 => &[(f, f), (0., 0.)],
            Self::Gentle2to1 => &[(f, f), (-12., -12.), (0., -6.)],
            Self::Glue4to1 => &[(f, f), (-12., -12.), (0., -9.)],
            Self::Brickwall => &[(f, f), (-12., -12.), (0., -12.)],
            Self::UpwardDownward => &[(f, f), (-48., -36.), (-24., -24.), (-12., -12.), (0., -6.)],
            Self::Gate => &[(f, f), (-48., f), (-44., -44.), (0., 0.)],
            Self::Expander => &[(f, f), ((f - 24.) * 0.5, f), (-24., -24.), (0., 0.)],
            Self::HardComparator => &[(f, 0.), (0., 0.)],
            Self::SoftSaturator => &[(f, f), (-12., -12.), (-6., -6.5), (-3., -4.5), (0., -3.5)],
        };
        let mut pos = MsegCurve {
            nodes: [MsegNode::default(); MAX_MSEG_NODES],
            num_nodes: points.len(),
        };
        for (node, &(x, y)) in pos.nodes.iter_mut().zip(points) {
            *node = MsegNode {
                time_x: 1. - x / f,
                level_y: 1. - y / f,
                tension: 0.,
            };
        }
        TransferCurve {
            floor,
            pos,
            neg: pos,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BakedTransferLut {
    pub floor: CurveFloorDb,
    pub lut_pos: [f32; 512],
    pub lut_neg: [f32; 512],
}
impl TransferCurve {
    pub fn bake(&self) -> BakedTransferLut {
        let table = |curve: &MsegCurve| {
            std::array::from_fn(|i| {
                self.floor.db() * (1. - unit(evaluate_mseg_curve(curve, i as f32 / 511.)))
            })
        };
        BakedTransferLut {
            floor: self.floor,
            lut_pos: table(&self.pos),
            lut_neg: table(&self.neg),
        }
    }
}
impl BakedTransferLut {
    fn eval(&self, table: &[f32; 512], db: f32) -> f32 {
        let x = unit(1. - db / self.floor.db()) * 511.;
        let i = (x as usize).min(510);
        table[i] + (table[i + 1] - table[i]) * (x - i as f32)
    }
    pub fn eval_pos_db(&self, db: f32) -> f32 {
        self.eval(&self.lut_pos, db)
    }
    pub fn eval_neg_db(&self, db: f32) -> f32 {
        self.eval(&self.lut_neg, db)
    }
}

/// Keep alive off-thread through audio shutdown. A paid ArcSwap guard
/// must never become the last owner of a retired table on the audio thread.
pub struct CurvePublisher {
    current: Arc<ArcSwap<BakedTransferLut>>,
    retired: Vec<Arc<BakedTransferLut>>,
}
#[derive(Clone)]
pub struct CurveReader(Arc<ArcSwap<BakedTransferLut>>);
impl CurvePublisher {
    pub fn new(curve: &TransferCurve) -> (Self, CurveReader) {
        let current = Arc::new(ArcSwap::from_pointee(curve.bake()));
        let reader = CurveReader(current.clone());
        (
            Self {
                current,
                retired: Vec::new(),
            },
            reader,
        )
    }
    pub fn publish(&mut self, curve: &TransferCurve) {
        self.retired.push(self.current.swap(Arc::new(curve.bake())));
        self.retired.retain(|lut| Arc::strong_count(lut) > 1);
    }
}
impl CurveReader {
    /// Prime once on the render thread before playback, then load per block.
    pub fn load(&self) -> Guard<Arc<BakedTransferLut>> {
        self.0.load()
    }
}

/// Normalized continuous values follow the single-band Comp knob order.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MbBandSettings {
    pub curve: TransferCurve,
    pub values: [f32; 11],
    pub mode: crate::CurveDynamicsMode,
    pub polarity: crate::CurvePolarityMode,
    pub filter: crate::DetectorFilterMode,
    pub enabled: bool,
    pub dc: bool,
    pub solo: bool,
    pub mute: bool,
}
impl Default for MbBandSettings {
    fn default() -> Self {
        Self {
            curve: Default::default(),
            values: [0.5, 0.588592, 0.5, 1., 0.5, 0., 0.5, 0.5, 0., 0.259384, 1.],
            mode: Default::default(),
            polarity: Default::default(),
            filter: Default::default(),
            enabled: true,
            dc: true,
            solo: false,
            mute: false,
        }
    }
}
impl MbBandSettings {
    pub fn params(&self) -> crate::CurveBandParams {
        let v = self.values.map(super::unit);
        let mut p = crate::FxSlotParams {
            enabled: self.enabled,
            comp_mode: self.mode,
            comp_polarity: self.polarity,
            comp_dc_block: self.dc,
            comp_sc_filter: self.filter,
            ..Default::default()
        }
        .comp_params(
            [v[0], v[1], v[2], v[3]],
            [v[4], v[5], v[6], v[7]],
            [v[8], v[9], v[10], 0.],
        );
        p.solo = self.solo;
        p.mute = self.mute;
        p
    }
}
#[derive(Clone, Debug, PartialEq)]
struct MbEntry {
    settings: [MbBandSettings; 5],
    tables: [Arc<BakedTransferLut>; 5],
}

/// Sparse bus:slot JSON. N is the total slot count across buses.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveBank<const N: usize> {
    mb: Box<[Arc<MbEntry>]>,
    slots: Box<[TransferCurve]>,
    tables: Box<[Arc<BakedTransferLut>]>,
}
pub type FxCurveBank = CurveBank<{ crate::NUM_FX_BUSES * crate::NUM_FX_SLOTS }>;
impl<const N: usize> Default for CurveBank<N> {
    fn default() -> Self {
        // All untouched slots share one immutable table. Edits replace only the selected entry.
        let curve = TransferCurve::default();
        let table = Arc::new(curve.bake());
        // Share untouched settings too. set_bands detaches only the slot being edited.
        let mb = Arc::new(MbEntry {
            settings: Default::default(),
            tables: std::array::from_fn(|_| table.clone()),
        });
        Self {
            mb: vec![mb; N].into(),
            slots: vec![curve; N].into(),
            tables: vec![table; N].into(),
        }
    }
}
impl<const N: usize> CurveBank<N> {
    pub fn bands(&self, bus: usize, slot: usize) -> &[MbBandSettings; 5] {
        &self.mb[bus * crate::NUM_FX_SLOTS + slot].settings
    }
    pub(crate) fn band_table(&self, bus: usize, slot: usize, i: usize) -> &BakedTransferLut {
        &self.mb[bus * crate::NUM_FX_SLOTS + slot].tables[i]
    }
    pub fn set_bands(&mut self, bus: usize, slot: usize, settings: [MbBandSettings; 5]) {
        let entry = Arc::make_mut(&mut self.mb[bus * crate::NUM_FX_SLOTS + slot]);
        for (i, b) in settings.iter().enumerate() {
            if b.curve != entry.settings[i].curve {
                entry.tables[i] = Arc::new(b.curve.bake());
            }
        }
        entry.settings = settings;
    }
    pub fn slot(&self, bus: usize, slot: usize) -> &TransferCurve {
        &self.slots[bus * crate::NUM_FX_SLOTS + slot]
    }
    pub(crate) fn table(&self, bus: usize, slot: usize) -> &BakedTransferLut {
        &self.tables[bus * crate::NUM_FX_SLOTS + slot]
    }
    pub fn set(&mut self, bus: usize, slot: usize, curve: TransferCurve) {
        let i = bus * crate::NUM_FX_SLOTS + slot;
        self.slots[i] = curve;
        self.tables[i] = Arc::new(curve.bake());
    }
}
impl<const N: usize> Serialize for CurveBank<N> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let default = TransferCurve::default();
        use serde::ser::SerializeMap;
        let default_bands = [MbBandSettings::default(); 5];
        let mut map = s.serialize_map(None)?;
        for (i, c) in self.slots.iter().enumerate() {
            let (bus, slot) = (i / crate::NUM_FX_SLOTS, i % crate::NUM_FX_SLOTS);
            if *c != default {
                map.serialize_entry(&format!("{bus}:{slot}"), c)?;
            }
            let bands = &self.mb[i].settings;
            if *bands != default_bands {
                map.serialize_entry(&format!("mb:{bus}:{slot}"), bands)?;
            }
        }
        map.end()
    }
}
impl<'de, const N: usize> Deserialize<'de> for CurveBank<N> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Entry {
            Bands(Box<[MbBandSettings; 5]>),
            Single(Box<TransferCurve>),
        }
        let map = std::collections::BTreeMap::<String, Entry>::deserialize(d)?;
        let mut bank = Self::default();
        for (key, curve) in map {
            if let Some((b, s)) = key.trim_start_matches("mb:").split_once(':')
                && let (Ok(b), Ok(s)) = (b.parse::<usize>(), s.parse::<usize>())
                && b < N.div_ceil(crate::NUM_FX_SLOTS)
                && s < crate::NUM_FX_SLOTS
                && b * crate::NUM_FX_SLOTS + s < N
            {
                match curve {
                    Entry::Single(c) => bank.set(b, s, *c),
                    Entry::Bands(bands) => bank.set_bands(b, s, *bands),
                }
            }
        }
        Ok(bank)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn factory_tables_and_json() {
        for floor in [CurveFloorDb::Db60, CurveFloorDb::Db72, CurveFloorDb::Db96] {
            for preset in TransferCurvePreset::ALL {
                let mut curve = preset.to_curve(floor);
                curve.neg = TransferCurvePreset::Gentle2to1.to_curve(floor).pos;
                let json = serde_json::to_string(&curve).unwrap();
                let decoded: TransferCurve = serde_json::from_str(&json).unwrap();
                assert_eq!(decoded, curve);
                let lut = curve.bake();
                for i in 0..=2044 {
                    let x = i as f32 / 2044.;
                    let db = floor.db() * (1. - x);
                    for (m, y) in [
                        (&curve.pos, lut.eval_pos_db(db)),
                        (&curve.neg, lut.eval_neg_db(db)),
                    ] {
                        let expected = floor.db() * (1. - evaluate_mseg_curve(m, x));
                        // At a corner the interpolation error is at most 1/4 cell times slope change.
                        let tolerance = if i % 4 == 0 {
                            0.001
                        } else if preset == TransferCurvePreset::Gate {
                            0.62
                        } else {
                            0.1
                        };
                        assert!(
                            (y - expected).abs() < tolerance,
                            "{floor:?} {preset:?} {x} {y} {expected}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn sparse_and_lenient() {
        let mut bank = CurveBank::<4>::default();
        bank.set(
            0,
            2,
            TransferCurvePreset::Glue4to1.to_curve(CurveFloorDb::Db72),
        );
        let json = serde_json::to_string(&bank).unwrap();
        assert_eq!(serde_json::from_str::<CurveBank<4>>(&json).unwrap(), bank);
        let c:TransferCurve=serde_json::from_str(r#"{"floor":"future","pos":{"num_nodes":99,"nodes":[{"level_y":3,"time_x":-2,"tension":-7}]}}"#).unwrap();
        assert_eq!(c.floor, CurveFloorDb::Db96);
        assert_eq!(c.pos.num_nodes, 32);
        assert_eq!(
            c.pos.nodes[0],
            MsegNode {
                time_x: 0.,
                level_y: 1.,
                tension: -1.
            }
        );
        assert_eq!(c.pos.nodes[31].time_x, 1.);
    }
}
