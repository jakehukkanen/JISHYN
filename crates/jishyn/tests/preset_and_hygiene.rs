//! Frozen preset snapshot locks, parameter ID stability checks, and anti-slop structural tests.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use jishyn::JishynPluginParams;
use jishyn::presets::JishynPatch;
use jishyn_dsp::WavetableBank;
use jishyn_dsp::mod_matrix::{ModDestination, ModMatrixSource};
use nih_plug::params::internals::ParamPtr;
use nih_plug::prelude::{GuiContext, Params, PluginApi, PluginState};

#[test]
fn reading_rack_order_preserves_pending_top_insert() {
    let params = JishynPluginParams::default();
    let mut order = jishyn_dsp::FxRackOrder::empty_explicit();
    assert!(order.insert_at(2, 0, 0));
    assert!(order.insert_at(2, 0, 1));
    params.fx_rack_order.store_value(order);

    // Both host parameter writes are still pending.
    assert!(params.reconciled_fx_rack_order().active_slots(2).is_empty());
    assert_eq!(params.fx_rack_order.snapshot().active_slots(2), &[1, 0]);
}

#[derive(Default)]
struct RecordingGuiContext {
    written: Mutex<HashMap<ParamPtr, f32>>,
    writes: std::sync::atomic::AtomicUsize,
}

impl RecordingGuiContext {
    fn write_count(&self) -> usize {
        self.writes.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn reset_write_count(&self) {
        self.writes.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    fn written_label(&self, params: &JishynPluginParams, target_id: &str) -> String {
        let (_, ptr, _) = params
            .param_map()
            .into_iter()
            .find(|(id, _, _)| id == target_id)
            .unwrap_or_else(|| panic!("Missing parameter ID '{target_id}'"));
        let norm = self
            .written
            .lock()
            .unwrap()
            .get(&ptr)
            .copied()
            .unwrap_or_else(|| unsafe { ptr.unmodulated_normalized_value() });
        // SAFETY: `ptr` comes from `params.param_map()` on a live `JishynPluginParams`.
        unsafe { ptr.normalized_value_to_string(norm, false) }
    }

    fn written_norm(&self, params: &JishynPluginParams, target_id: &str) -> f32 {
        let (_, ptr, _) = params
            .param_map()
            .into_iter()
            .find(|(id, _, _)| id == target_id)
            .unwrap_or_else(|| panic!("Missing parameter ID '{target_id}'"));
        self.written
            .lock()
            .unwrap()
            .get(&ptr)
            .copied()
            .unwrap_or_else(|| unsafe { ptr.unmodulated_normalized_value() })
    }
}

impl GuiContext for RecordingGuiContext {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }

    fn request_resize(&self) -> bool {
        false
    }

    unsafe fn raw_begin_set_parameter(&self, _param: ParamPtr) {}

    unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, normalized: f32) {
        self.written.lock().unwrap().insert(param, normalized);
        self.writes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    unsafe fn raw_end_set_parameter(&self, _param: ParamPtr) {}

    fn get_state(&self) -> PluginState {
        PluginState {
            version: String::new(),
            params: Default::default(),
            fields: Default::default(),
        }
    }

    fn set_state(&self, _state: PluginState) {}
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/jishyn has workspace root")
        .to_path_buf()
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(|e| e.ok()) {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

#[test]
fn frozen_legacy_v1_fixture_migrates_cleanly() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/legacy_v1.json");
    let patch = JishynPatch::load_from_file(&fixture).expect("load frozen v1 fixture");

    let params = Arc::new(JishynPluginParams::default());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui_ctx: Arc<dyn GuiContext> = rec.clone();
    let bank = Arc::new(WavetableBank::new());
    patch.apply(&params, &gui_ctx, &bank);

    // v0.1 10-variant normalized FX types migrate cleanly
    assert_eq!(rec.written_label(&params, "fx_type_1"), "Reverb");
    assert_eq!(rec.written_label(&params, "fx_type_2"), "Distortion");
    assert_eq!(rec.written_label(&params, "fx_type_3"), "Dispersion");
    assert_eq!(rec.written_label(&params, "bus_b_fx_type_1"), "Clipper");

    // Legacy enum name aliases migrate cleanly
    assert_eq!(
        rec.written_label(&params, "fx_bus_topo"),
        "Serial (A -> B | C)"
    );
    assert_eq!(rec.written_label(&params, "f1_out_bus"), "Bus C");
    assert_eq!(rec.written_label(&params, "ins_mode_1"), "T -> M");
    assert_eq!(rec.written_label(&params, "ins_pos_1"), "| F1");

    // ModMatrix slot preserved
    let mat = params.mod_matrix.snapshot();
    assert!(mat.slots[0].enabled);
    assert_eq!(mat.slots[0].source, ModMatrixSource::Env2);
    assert_eq!(mat.slots[0].destination, ModDestination::Filter1Cutoff);
    assert!((mat.slots[0].depth - 0.45).abs() < 1e-4);
}

#[test]
fn frozen_current_v2_fixture_resolves_and_persists_cleanly() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/current_v2.json");
    let patch = JishynPatch::load_from_file(&fixture).expect("load frozen v2 fixture");

    let params = Arc::new(JishynPluginParams::default());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui_ctx: Arc<dyn GuiContext> = rec.clone();
    let bank = Arc::new(WavetableBank::new());
    let macro_names = patch.apply(&params, &gui_ctx, &bank);

    assert!((rec.written_norm(&params, "mpe_en") - 1.0).abs() < 1e-4);
    assert_eq!(rec.written_label(&params, "mpe_pb"), "48");
    assert_eq!(rec.written_label(&params, "fx_bus_topo"), "A+B -> C");
    assert_eq!(rec.written_label(&params, "fx_type_1"), "OTT");
    assert_eq!(rec.written_label(&params, "fx_stack_1"), "2");
    assert!((rec.written_norm(&params, "fx_p1_1") - 0.75).abs() < 1e-4);
    assert_eq!(rec.written_label(&params, "bus_b_fx_type_1"), "Dispersion");
    assert_eq!(rec.written_label(&params, "bus_c_fx_type_1"), "Limiter");
    assert_eq!(rec.written_label(&params, "flt_mode_1"), "Scream");
    assert_eq!(rec.written_label(&params, "flt_slope_1"), "24 dB");
    assert_eq!(macro_names[0], "OTT AMT");

    // Legacy v2 preset without `fx_rack_order` automatically builds explicit active lane order
    let recalled_order = params.fx_rack_order.snapshot();
    assert!(recalled_order.explicit);
    assert_eq!(recalled_order.active_slots(0), &[0]);
    assert_eq!(recalled_order.active_slots(1), &[0]);
    assert_eq!(recalled_order.active_slots(2), &[0]);

    // Capture -> JSON -> reload preserves mod_matrix, modseq_steps, fx_rack_order, macro_names, and captured params
    let captured = JishynPatch::capture("roundtrip", &params);
    let json = serde_json::to_string(&captured).expect("serialize captured patch");
    let reloaded: JishynPatch = serde_json::from_str(&json).expect("deserialize captured patch");
    assert_eq!(reloaded.mod_matrix, params.mod_matrix.snapshot());
    assert_eq!(reloaded.modseq_steps, params.modseq_steps.snapshot());
    assert_eq!(reloaded.fx_rack_order, captured.fx_rack_order);
    assert_eq!(reloaded.macro_names[0], "OTT AMT");
    assert_eq!(reloaded.params, captured.params);
    assert!(
        !reloaded.params.contains_key("fx_type_30"),
        "Inactive extended slot 30 should be omitted from compact preset JSON"
    );
}

#[test]
fn phase_b_30_slot_mod_destination_and_fx_rack_order_serde_roundtrip() {
    use jishyn_dsp::{FxRackOrder, ModDestination};

    let cases = [
        ("\"Fx1P1\"", ModDestination::fx_bus_slot_param(0, 0, 0)),
        ("\"Fx8P4\"", ModDestination::fx_bus_slot_param(0, 7, 3)),
        ("\"BusAFx1P5\"", ModDestination::fx_bus_slot_param(0, 0, 4)),
        (
            "\"BusAFx30P16\"",
            ModDestination::fx_bus_slot_param(0, 29, 15),
        ),
        (
            "\"BusBFx8P16\"",
            ModDestination::fx_bus_slot_param(1, 7, 15),
        ),
        (
            "\"BusCFx30P1\"",
            ModDestination::fx_bus_slot_param(2, 29, 0),
        ),
        ("\"Filter1Cutoff\"", ModDestination::Filter1Cutoff),
        ("\"BusCLevel\"", ModDestination::BusCLevel),
    ];
    for (json, expected) in cases {
        let parsed: ModDestination = serde_json::from_str(json).expect("parse ModDestination");
        assert_eq!(parsed, expected);
        let encoded = serde_json::to_string(&parsed).expect("serialize ModDestination");
        assert_eq!(encoded, json);
    }

    let mut order = FxRackOrder::empty_explicit();
    assert!(order.insert_at(0, 0, 29));
    assert!(order.insert_at(0, 0, 2));
    assert!(order.insert_at(2, 0, 15));
    let json = serde_json::to_string(&order).expect("serialize FxRackOrder");
    let decoded: FxRackOrder = serde_json::from_str(&json).expect("deserialize FxRackOrder");
    assert_eq!(decoded, order);
    assert_eq!(decoded.active_slots(0), &[2, 29]);
    assert_eq!(decoded.active_slots(2), &[15]);
}

#[test]
fn canonical_parameter_ids_are_unique_and_stable() {
    let params = JishynPluginParams::default();
    let map = params.param_map();
    let mut seen = HashSet::with_capacity(map.len());
    for (id, _, _) in &map {
        assert!(
            seen.insert(id.as_str()),
            "Duplicate nih-plug parameter ID: {id}"
        );
    }

    // Core frozen IDs that must never be renamed without an explicit migration
    let required_ids = [
        "master_vol",
        "dc_blocker",
        "master_limiter",
        "modseq_swing",
        "hq_mode",
        "mono_legato",
        "glide_ms",
        "pb_range",
        "mpe_en",
        "mpe_pb",
        "amp_atk",
        "amp_dec",
        "amp_sus",
        "amp_rel",
        "bus_a_lvl",
        "bus_a_pan",
        "bus_b_lvl",
        "bus_b_pan",
        "bus_c_lvl",
        "bus_c_pan",
        "fx_bus_topo",
        "sub_en",
        "sub_cutoff",
        "sub_drive",
        "sub_lvl",
        "fx_type_1",
        "mbc_n_1",
        "fx_en_1",
        "fx_stack_1",
        "fx_p1_1",
        "bus_b_fx_type_1",
        "bus_c_fx_type_1",
        "flt_mode_1",
        "flt_slope_1",
        "ins_mode_1",
        "ins_pos_1",
        "ms_mode_1",
        "ms_sync_1",
        "ms_rate_1",
    ];
    for id in required_ids {
        assert!(
            seen.contains(id),
            "Canonical parameter ID '{id}' is missing (accidental rename breaks presets!)"
        );
    }
}

#[test]
fn all_plugins_share_canonical_vendor_string() -> std::io::Result<()> {
    let root = workspace_root();
    let mut sources = vec![root.join("crates/jishyn/src/lib.rs")];
    for entry in std::fs::read_dir(root.join("crates/plugins"))? {
        let path = entry?.path().join("src/lib.rs");
        if path.try_exists()? {
            sources.push(path);
        }
    }
    sources.sort();

    for path in sources {
        let source = std::fs::read_to_string(&path)?;
        assert!(
            source
                .lines()
                .any(|line| line.trim() == r#"const VENDOR: &'static str = "Jake Hukkanen";"#),
            "{} must declare Jake Hukkanen as VENDOR",
            path.display()
        );
    }
    Ok(())
}

#[test]
fn anti_slop_no_raw_hex_colors_in_editor_or_ui_rust_outside_theme() {
    let root = workspace_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("crates/jishyn/src/editor"), &mut files);
    collect_rs_files(&root.join("crates/jishyn-ui/src"), &mut files);

    for path in files {
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname == "theme.rs" {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("read rs file");
        let prod_src = src.split("#[cfg(test)]").next().unwrap_or(&src);
        for (line_idx, line) in prod_src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let bytes = code.as_bytes();
            let mut i = 0;
            while i + 7 < bytes.len() {
                if bytes[i] == b'"' && bytes[i + 1] == b'#' {
                    let hex_len = bytes[i + 2..]
                        .iter()
                        .take_while(|b| b.is_ascii_hexdigit())
                        .count();
                    if (hex_len == 6 || hex_len == 8) && bytes.get(i + 2 + hex_len) == Some(&b'"') {
                        panic!(
                            "Raw hardcoded hex color in {}:{} -> {}",
                            path.display(),
                            line_idx + 1,
                            line.trim()
                        );
                    }
                }
                i += 1;
            }
        }
    }
}

#[test]
fn anti_slop_no_add_timer_no_zindex_in_fx_scrollview_and_no_focus_within() {
    let root = workspace_root();

    // 1. Zero cx.add_timer calls across editor/, jishyn-ui/, and plugins/ (vizia_baseview never calls cx.process_timers())
    let mut ui_files = Vec::new();
    collect_rs_files(&root.join("crates/jishyn/src/editor"), &mut ui_files);
    collect_rs_files(&root.join("crates/jishyn-ui/src"), &mut ui_files);
    collect_rs_files(&root.join("crates/plugins"), &mut ui_files);
    let mut timer_hits = Vec::new();
    for path in &ui_files {
        let src = std::fs::read_to_string(path).expect("read ui file");
        let prod_src = src.split("#[cfg(test)]").next().unwrap_or(&src);
        for (idx, line) in prod_src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if code.contains("add_timer(") {
                timer_hits.push(format!("{}:{}", path.display(), idx + 1));
            }
        }
    }
    assert!(
        timer_hits.is_empty(),
        "Forbidden cx.add_timer() calls (vizia_baseview never calls process_timers(); use FrameSyncView + Binding on FrameSyncToken instead): {timer_hits:?}"
    );

    // 2. Positive z-index escapes the lane ScrollView clip. Only root overlays are exempt.
    let mut fx_ui_files = Vec::new();
    collect_rs_files(
        &root.join("crates/jishyn/src/editor/fx_rack"),
        &mut fx_ui_files,
    );
    collect_rs_files(
        &root.join("crates/jishyn-ui/src/fx_units"),
        &mut fx_ui_files,
    );
    let rack = root.join("crates/jishyn-ui/src/fx_rack");
    collect_rs_files(&rack, &mut fx_ui_files);
    let root_overlays = [rack.join("picker_menu.rs"), rack.join("drag_overlay.rs")];
    for path in &fx_ui_files {
        if root_overlays.contains(path) {
            continue;
        }
        let src = std::fs::read_to_string(path).expect("read fx ui file");
        let prod_src = src.split("#[cfg(test)]").next().unwrap_or(&src);
        for (idx, line) in prod_src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !code.contains(".z_index("),
                "Forbidden .z_index() inside ScrollView FX UI at {}:{}",
                path.display(),
                idx + 1
            );
            assert!(
                !code.to_ascii_lowercase().contains("snapin"),
                "Use 'FX Unit' (fx_unit), never 'snapin', at {}:{}",
                path.display(),
                idx + 1
            );
        }
    }

    // 3. Zero :focus-within in theme.css
    let css = std::fs::read_to_string(root.join("crates/jishyn-ui/src/theme.css"))
        .expect("read theme.css");
    assert!(
        !css.contains(":focus-within"),
        "Unsupported Vizia CSS selector :focus-within crashes Ableton Live"
    );

    // 4. Zero bare femtovg `.scissor(` calls across UI crates (overwrites ScrollView clip rect;
    // always use `.intersect_scissor(` instead).
    let mut scissor_hits = Vec::new();
    for path in &ui_files {
        let src = std::fs::read_to_string(path).expect("read ui file");
        let prod_src = src.split("#[cfg(test)]").next().unwrap_or(&src);
        for (idx, line) in prod_src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if code.contains(".scissor(") {
                scissor_hits.push(format!("{}:{}", path.display(), idx + 1));
            }
        }
    }
    assert!(
        scissor_hits.is_empty(),
        "Forbidden bare .scissor() calls (overwrites ScrollView clip rect; use .intersect_scissor() instead): {scissor_hits:?}"
    );
}

#[test]
fn mod_matrix_256_slots_trimmed_json_roundtrip_and_4_slot_modseq_migration() {
    use jishyn_dsp::{ModMatrixState, ModSeqStepBank, NUM_MODSEQS};

    let empty = ModMatrixState::default();
    let empty_json = serde_json::to_string(&empty).expect("serialize empty matrix");
    assert_eq!(empty_json, r#"{"slots":[]}"#);

    let mut small = ModMatrixState::default();
    small.assign_or_update(ModMatrixSource::Env5, ModDestination::Filter1Cutoff, 0.5);
    small.assign_or_update(ModMatrixSource::ModSeq8, ModDestination::Osc2Pan, -0.3);
    let json = serde_json::to_string(&small).expect("serialize compact matrix");
    let parsed_val: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed_val["slots"].as_array().unwrap().len(), 2);

    let decoded: ModMatrixState = serde_json::from_str(&json).expect("deserialize compact matrix");
    assert_eq!(decoded, small);
    assert!(decoded.is_source_routed(ModMatrixSource::Env5));
    assert!(decoded.is_source_routed(ModMatrixSource::ModSeq8));

    // Legacy 4-slot ModSeqStepBank JSON pads cleanly to 8 slots
    let default_bank = ModSeqStepBank::default();
    let legacy_json = serde_json::json!({
        "seqs": &default_bank.seqs[0..4],
        "msegs": &default_bank.msegs[0..4],
    });
    let decoded_bank: ModSeqStepBank =
        serde_json::from_value(legacy_json).expect("deserialize 4-slot ModSeqStepBank");
    assert_eq!(decoded_bank.seqs[0..4], default_bank.seqs[0..4]);
    assert_eq!(decoded_bank.msegs[0..4], default_bank.msegs[0..4]);
    assert_eq!(decoded_bank.seqs.len(), NUM_MODSEQS);
    assert_eq!(decoded_bank.msegs.len(), NUM_MODSEQS);

    // Legacy v0.4.x 16-step rows without `span` field deserialize cleanly and pad to 32 steps
    let legacy_16step_row = serde_json::json!([
        {"start_level": 1.0, "end_level": 0.0, "tension": 0.0, "shape": "RampDown"},
        {"start_level": 0.5, "end_level": 0.5, "tension": 0.0, "shape": "Flat"}
    ]);
    let legacy_16_bank = serde_json::json!({
        "seqs": [legacy_16step_row],
        "msegs": [&default_bank.msegs[0]]
    });
    let decoded_16: ModSeqStepBank =
        serde_json::from_value(legacy_16_bank).expect("deserialize legacy 16-step row");
    assert_eq!(decoded_16.seqs[0].len(), 32);
    assert_eq!(decoded_16.seqs[0][0].span, jishyn_dsp::ModSeqStepSpan::Full);
    assert_eq!(decoded_16.seqs[0][0].start_level, 1.0);
    assert_eq!(decoded_16.seqs[0][16], jishyn_dsp::ModSeqStep::default());

    // ModSeqStepSpan::Quarter1..=Quarter4 JSON serde roundtrip
    let mut quarter_bank = ModSeqStepBank::default();
    let q_spans = [
        jishyn_dsp::ModSeqStepSpan::Quarter1,
        jishyn_dsp::ModSeqStepSpan::Quarter2,
        jishyn_dsp::ModSeqStepSpan::Quarter3,
        jishyn_dsp::ModSeqStepSpan::Quarter4,
    ];
    let q_shapes = [
        jishyn_dsp::ModSeqStepShape::RampDown3x,
        jishyn_dsp::ModSeqStepShape::TriSine3x,
        jishyn_dsp::ModSeqStepShape::Square3x,
        jishyn_dsp::ModSeqStepShape::TriSine3x,
    ];
    for (i, (&span, &shape)) in q_spans.iter().zip(q_shapes.iter()).enumerate() {
        quarter_bank.seqs[0][i] = jishyn_dsp::ModSeqStep::stamped_with_span(shape, 0.8, 0.0, span);
    }
    let q_json = serde_json::to_string(&quarter_bank).expect("serialize quarter spans");
    let q_decoded: ModSeqStepBank =
        serde_json::from_str(&q_json).expect("deserialize quarter spans");
    assert_eq!(q_decoded.seqs[0][..4], quarter_bank.seqs[0][..4]);
}

#[test]
fn legacy_v1_modseq_num_steps_rescales_from_16_to_32_and_defaults_row_params() {
    let v1_json = serde_json::json!({
        "version": 1,
        "name": "Legacy16Step",
        "params": {
            "ms_steps_1": 6.0 / 14.0,
            "ms_steps_2": 1.0,
            "ms_sync_1": 1.0 / 3.0,
            "ms_sync_2": 1.0
        }
    });
    let patch: JishynPatch = serde_json::from_value(v1_json).expect("deserialize v1 patch");
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui_ctx: Arc<dyn GuiContext> = rec.clone();
    patch.apply(&params, &gui_ctx, &bank);

    assert_eq!(rec.written_label(&params, "ms_steps_1"), "8");
    assert_eq!(rec.written_label(&params, "ms_steps_2"), "16");
    assert_eq!(rec.written_label(&params, "ms_sync_1"), "Straight");
    assert_eq!(rec.written_label(&params, "ms_sync_2"), "Dotted");
    assert_eq!(rec.written_label(&params, "ms_snum_1"), "1");
    assert_eq!(rec.written_label(&params, "ms_sden_1"), "16");
    assert!((rec.written_norm(&params, "ms_row_1") - 0.0).abs() < 1e-5);
    assert!((rec.written_norm(&params, "ms_row_mode_1") - 0.0).abs() < 1e-5);
}

#[test]
fn legacy_16_node_mseg_curve_deserializes_into_32_node_array() {
    let legacy_16_json = serde_json::json!({
        "nodes": vec![serde_json::json!({"time_x": 0.0, "level_y": 0.25, "tension": 0.0}); 16],
        "num_nodes": 2
    });
    let decoded: jishyn_dsp::MsegCurve =
        serde_json::from_value(legacy_16_json).expect("decode legacy 16-node MsegCurve");
    assert_eq!(decoded.num_nodes, 2);
    assert!((decoded.nodes[0].level_y - 0.25).abs() < 1e-6);
}

#[test]
fn diffed_preset_apply_skips_unchanged_params_and_meets_latency_budget() {
    let v2_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/current_v2.json");
    let v1_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/legacy_v1.json");
    let v2_patch = JishynPatch::load_from_file(&v2_path).expect("load current_v2");
    let v1_patch = JishynPatch::load_from_file(&v1_path).expect("load legacy_v1");

    let params = Arc::new(JishynPluginParams::default());
    let param_index = jishyn::presets::build_param_index(&params);
    let total_params = param_index.len();
    let rec = Arc::new(RecordingGuiContext::default());
    let gui_ctx: Arc<dyn GuiContext> = rec.clone();
    let bank = Arc::new(WavetableBank::new());

    // Loading a preset with 3 active FX slots from INIT must write < 15% of total parameters.
    v2_patch.apply_with_param_index(
        &params,
        &gui_ctx,
        &bank,
        &param_index,
        Some([None, None, None, None]),
    );
    let first_writes = rec.write_count();
    assert!(
        first_writes > 0 && first_writes * 100 < total_params * 15,
        "Expected diffed apply to write < 15% of {total_params} params, wrote {first_writes}"
    );

    // Applying a patch whose values already match current params must emit 0 parameter writes.
    let current_snapshot = JishynPatch::capture("Current", &params);
    rec.reset_write_count();
    current_snapshot.apply_with_param_index(
        &params,
        &gui_ctx,
        &bank,
        &param_index,
        Some([None, None, None, None]),
    );
    assert_eq!(
        rec.write_count(),
        0,
        "Applying identical patch must emit zero host param callbacks"
    );

    // init_patch must reset fx_rack_order to empty across all 3 buses.
    jishyn::presets::init_patch_with_param_index(&params, &gui_ctx, &bank, &param_index);
    let order = params.fx_rack_order.snapshot();
    for bus in 0..jishyn_dsp::NUM_FX_BUSES {
        assert!(
            order.active_slots(bus).is_empty(),
            "init_patch must clear fx_rack_order on bus {bus}"
        );
    }

    // Native timing gate: 50 alternating preset loads well within 20 ms/load even in debug builds.
    let start = std::time::Instant::now();
    for i in 0..50 {
        let patch = if i % 2 == 0 { &v2_patch } else { &v1_patch };
        patch.apply_with_param_index(
            &params,
            &gui_ctx,
            &bank,
            &param_index,
            Some([None, None, None, None]),
        );
    }
    let elapsed = start.elapsed();
    let avg_ms = elapsed.as_secs_f64() * 1000.0 / 50.0;
    assert!(
        avg_ms < 20.0,
        "Preset apply latency regression: avg {avg_ms:.2} ms/load (total {elapsed:?})"
    );
}

#[test]
fn delta_fx_provisioning_skips_off_slots_and_recovers_from_ring_overflow() {
    let params = Arc::new(JishynPluginParams::default());
    let swap_queue = jishyn_dsp::FxEngineSwapQueue::new(48_000.0);

    // INIT -> INIT (all Off): zero commands pushed and no pending provision.
    jishyn::presets::provision_changed_fx(&params, &swap_queue, [0; jishyn_dsp::NUM_FX_BUSES]);
    assert!(!swap_queue.has_pending_provision());

    // Flood the swap queue without draining (simulating rapid preset spam while audio is paused):
    // 20 active slots * 4 stages * 30 loads = 2400 > 2048 ring capacity.
    let mut heavy_params = JishynPluginParams::default();
    let mut heavy_mask = 0u32;
    for (slot_idx, slot) in heavy_params.fx_slots.iter_mut().enumerate().take(20) {
        heavy_mask |= 1u32 << slot_idx;
        slot.fx_type = nih_plug::prelude::EnumParam::new("FX Type", jishyn::FxTypeParam::Ott);
    }
    for _ in 0..30 {
        jishyn::presets::provision_changed_fx(&heavy_params, &swap_queue, [heavy_mask, 0, 0]);
    }
    assert!(
        swap_queue.has_pending_provision(),
        "Overflowing cmd_ring must mark provision_mask so FxProvisionWorker heals slots"
    );
}

fn write_f32_mono_wav(path: &Path, samples: &[f32]) {
    let data_bytes = (samples.len() * 4) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM/IEEE chunk size
    buf.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&44100u32.to_le_bytes()); // sample rate
    buf.extend_from_slice(&(44100u32 * 4).to_le_bytes()); // byte rate
    buf.extend_from_slice(&4u16.to_le_bytes()); // block align
    buf.extend_from_slice(&32u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, buf).unwrap();
}

#[test]
fn wavetable_cache_reuses_arc_and_oversized_wav_caps_at_max_frames() {
    let dir = std::env::temp_dir().join(format!("jishyn_wt_cache_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Small single-cycle WAV for cache hit verification.
    let small_path = dir.join("sine.wav");
    let sine_samples: Vec<f32> = (0..jishyn_dsp::FRAME_LEN)
        .map(|i| (std::f32::consts::TAU * i as f32 / jishyn_dsp::FRAME_LEN as f32).sin())
        .collect();
    write_f32_mono_wav(&small_path, &sine_samples);
    let wt1 = jishyn::presets::load_wavetable_cached(&small_path).expect("first cached load");
    let wt2 = jishyn::presets::load_wavetable_cached(&small_path).expect("second cached load");
    assert!(
        Arc::ptr_eq(&wt1, &wt2),
        "Unchanged WAV file should return identical cached Arc<Wavetable>"
    );

    // Oversized WAV exceeding MAX_FRAMES should cap cleanly at MAX_FRAMES without reading excess.
    let big_path = dir.join("oversized.wav");
    let total_samples = (jishyn_dsp::MAX_FRAMES + 4) * jishyn_dsp::FRAME_LEN;
    let big_samples: Vec<f32> = (0..total_samples).map(|i| (i % 64) as f32 / 64.0).collect();
    write_f32_mono_wav(&big_path, &big_samples);
    let big_wt = jishyn_dsp::Wavetable::load_from_wav(&big_path).expect("load oversized wav");
    assert_eq!(big_wt.num_frames, jishyn_dsp::MAX_FRAMES);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn oversized_patch_rejected_and_step_preset_skips_corrupt_and_duplicate_names() {
    let dir = std::env::temp_dir().join(format!("jishyn_step_robust_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("A")).unwrap();
    std::fs::create_dir_all(dir.join("B")).unwrap();

    // 1. Oversized patch rejected before reading contents.
    let huge_path = dir.join("huge.json");
    let huge_file = std::fs::File::create(&huge_path).unwrap();
    huge_file
        .set_len(jishyn::presets::MAX_PATCH_FILE_BYTES + 1)
        .unwrap();
    drop(huge_file);
    assert!(
        JishynPatch::load_from_file(&huge_path).is_err(),
        "Patch exceeding MAX_PATCH_FILE_BYTES must be rejected"
    );
    let _ = std::fs::remove_file(&huge_path);

    // 2. Duplicate preset names in separate subfolders + corrupt middle file.
    let p_a = dir.join("A/Reese.json");
    let p_corrupt = dir.join("A/ZZZ_Corrupt.json");
    let p_b = dir.join("B/Reese.json");
    let mut patch_a = JishynPatch::default();
    patch_a.name = "Reese A".to_string();
    patch_a.save_to_file(&p_a).unwrap();
    std::fs::write(&p_corrupt, "{ not valid json !!!").unwrap();
    let mut patch_b = JishynPatch::default();
    patch_b.name = "Reese B".to_string();
    patch_b.save_to_file(&p_b).unwrap();

    let tree = jishyn::presets::scan_preset_tree(dir.to_str());
    let entries = jishyn::presets::flatten_directory_tree(&tree);
    assert_eq!(entries.len(), 3);

    // Stepping forward from A/Reese.json must skip A/ZZZ_Corrupt.json and land on B/Reese.json.
    let (loaded, name, path) =
        jishyn::presets::select_next_valid_preset(&entries, Some(&p_a), "Reese", 1)
            .expect("should skip corrupt file");
    assert_eq!(name, "Reese");
    assert_eq!(path, p_b);
    assert_eq!(loaded.name, "Reese B");

    // Stepping forward from B/Reese.json (matching by exact path, not duplicate name) wraps to A/Reese.json.
    let (loaded2, _, path2) =
        jishyn::presets::select_next_valid_preset(&entries, Some(&p_b), "Reese", 1)
            .expect("should wrap cleanly from B/Reese to A/Reese");
    assert_eq!(path2, p_a);
    assert_eq!(loaded2.name, "Reese A");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wavetable_v1_v2_basic_shapes_migrate_to_interp_while_v3_keeps_snapping() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());

    // 1. v2 patch with enum_names["wt_select_1"] = "Basic Shapes" -> "Basic Shapes Interp"
    //    and unrecognized enum_names["wt_select_2"] falling back to plain_params (0.0 -> "Basic Shapes Interp").
    let rec_v2_names = Arc::new(RecordingGuiContext::default());
    let gui_v2_names: Arc<dyn GuiContext> = rec_v2_names.clone();
    let mut v2_names = JishynPatch::default();
    v2_names.version = 2;
    v2_names
        .enum_names
        .insert("wt_select_1".to_string(), "Basic Shapes".to_string());
    v2_names
        .enum_names
        .insert("wt_select_2".to_string(), "Legacy Unknown".to_string());
    v2_names.plain_params.insert("wt_select_2".to_string(), 0.0);
    v2_names.apply(&params, &gui_v2_names, &bank);
    assert_eq!(
        rec_v2_names.written_label(&params, "wt_select_1"),
        "Basic Shapes Interp"
    );
    assert_eq!(
        rec_v2_names.written_label(&params, "wt_select_2"),
        "Basic Shapes Interp"
    );

    // 2. v2 patch with plain_params only (using non-default target oscillators):
    //    0.0 -> Basic Shapes Interp, 1.0 -> Digital Formant, 4.0 -> Custom .WAV
    let rec_v2_plain = Arc::new(RecordingGuiContext::default());
    let gui_v2_plain: Arc<dyn GuiContext> = rec_v2_plain.clone();
    let mut v2_plain = JishynPatch::default();
    v2_plain.version = 2;
    v2_plain.plain_params.insert("wt_select_2".to_string(), 0.0);
    v2_plain.plain_params.insert("wt_select_1".to_string(), 1.0);
    v2_plain.plain_params.insert("wt_select_3".to_string(), 4.0);
    v2_plain.apply(&params, &gui_v2_plain, &bank);
    assert_eq!(
        rec_v2_plain.written_label(&params, "wt_select_2"),
        "Basic Shapes Interp"
    );
    assert_eq!(
        rec_v2_plain.written_label(&params, "wt_select_1"),
        "Digital Formant"
    );
    assert_eq!(
        rec_v2_plain.written_label(&params, "wt_select_3"),
        "Custom .WAV"
    );

    // 3. v1 patch with normalized params only (using non-default target oscillators):
    //    0.0 -> Basic Shapes Interp, 0.25 -> Digital Formant, 1.0 -> Custom .WAV
    let rec_v1 = Arc::new(RecordingGuiContext::default());
    let gui_v1: Arc<dyn GuiContext> = rec_v1.clone();
    let mut v1 = JishynPatch::default();
    v1.version = 1;
    v1.params.insert("wt_select_2".to_string(), 0.0);
    v1.params.insert("wt_select_1".to_string(), 0.25);
    v1.params.insert("wt_select_3".to_string(), 1.0);
    v1.apply(&params, &gui_v1, &bank);
    assert_eq!(
        rec_v1.written_label(&params, "wt_select_2"),
        "Basic Shapes Interp"
    );
    assert_eq!(
        rec_v1.written_label(&params, "wt_select_1"),
        "Digital Formant"
    );
    assert_eq!(rec_v1.written_label(&params, "wt_select_3"), "Custom .WAV");

    // 4. v3 patch keeps "Basic Shapes" (snapping) and "Basic Shapes Interp" distinct.
    let rec_v3 = Arc::new(RecordingGuiContext::default());
    let gui_v3: Arc<dyn GuiContext> = rec_v3.clone();
    let mut v3 = JishynPatch::default();
    v3.version = 3;
    v3.enum_names
        .insert("wt_select_1".to_string(), "Basic Shapes".to_string());
    v3.enum_names
        .insert("wt_select_2".to_string(), "Basic Shapes Interp".to_string());
    v3.apply(&params, &gui_v3, &bank);
    assert_eq!(rec_v3.written_label(&params, "wt_select_1"), "Basic Shapes");
    assert_eq!(
        rec_v3.written_label(&params, "wt_select_2"),
        "Basic Shapes Interp"
    );
}

#[test]
fn v1_to_v3_osc_warp_migration_handles_swap_and_direct_modes() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());

    // 1. Legacy PmThenWarp with both WARP and MOD active -> swaps WARP1=MOD, WARP2=WARP
    //    and swaps Osc1Warp <-> Osc1ModDepth in ModMatrixState.
    let rec_swap = Arc::new(RecordingGuiContext::default());
    let gui_swap: Arc<dyn GuiContext> = rec_swap.clone();
    let mut p_swap = JishynPatch::default();
    p_swap.version = 3;
    p_swap.enum_names.insert("warp_mode_1".into(), "B+".into());
    p_swap.params.insert("warp_amt_1".into(), 0.75);
    p_swap.enum_names.insert("mod_src_1".into(), "Osc 2".into());
    p_swap.enum_names.insert("mod_type_1".into(), "PM".into());
    p_swap.params.insert("mod_depth_1".into(), 0.40);
    p_swap
        .enum_names
        .insert("mod_order_1".into(), "PM>W".into());
    p_swap.mod_matrix.slots[0].enabled = true;
    p_swap.mod_matrix.slots[0].source = ModMatrixSource::Env2;
    p_swap.mod_matrix.slots[0].destination = ModDestination::Osc1Warp;
    p_swap.mod_matrix.slots[0].depth = 0.5;
    p_swap.mod_matrix.slots[1].enabled = true;
    p_swap.mod_matrix.slots[1].source = ModMatrixSource::ModSeq1;
    p_swap.mod_matrix.slots[1].destination = ModDestination::Osc1ModDepth;
    p_swap.mod_matrix.slots[1].depth = 0.3;

    p_swap.apply(&params, &gui_swap, &bank);
    assert_eq!(rec_swap.written_label(&params, "warp_mode_1"), "FM 2");
    assert!((rec_swap.written_norm(&params, "warp_amt_1") - 0.40).abs() < 1e-5);
    assert_eq!(rec_swap.written_label(&params, "warp2_mode_1"), "B+");
    assert!((rec_swap.written_norm(&params, "mod_depth_1") - 0.75).abs() < 1e-5);
    let mm_swapped = params.mod_matrix.snapshot();
    assert_eq!(
        mm_swapped.slots[0].destination,
        ModDestination::Osc1ModDepth
    );
    assert_eq!(mm_swapped.slots[1].destination, ModDestination::Osc1Warp);

    // 2. Legacy WarpThenPm with both active -> direct WARP1=WARP, WARP2=MOD (no swap).
    let rec_direct = Arc::new(RecordingGuiContext::default());
    let gui_direct: Arc<dyn GuiContext> = rec_direct.clone();
    let mut p_direct = JishynPatch::default();
    p_direct.version = 3;
    p_direct
        .enum_names
        .insert("warp_mode_1".into(), "SP".into());
    p_direct.params.insert("warp_amt_1".into(), 0.60);
    p_direct
        .enum_names
        .insert("mod_src_1".into(), "Osc 3".into());
    p_direct.enum_names.insert("mod_type_1".into(), "RM".into());
    p_direct.params.insert("mod_depth_1".into(), 0.80);
    p_direct
        .enum_names
        .insert("mod_order_1".into(), "W>FM".into());
    p_direct.mod_matrix.slots[0].enabled = true;
    p_direct.mod_matrix.slots[0].source = ModMatrixSource::Env2;
    p_direct.mod_matrix.slots[0].destination = ModDestination::Osc1Warp;

    p_direct.apply(&params, &gui_direct, &bank);
    assert_eq!(rec_direct.written_label(&params, "warp_mode_1"), "SP");
    assert!((rec_direct.written_norm(&params, "warp_amt_1") - 0.60).abs() < 1e-5);
    assert_eq!(rec_direct.written_label(&params, "warp2_mode_1"), "RM 3");
    assert!((rec_direct.written_norm(&params, "mod_depth_1") - 0.80).abs() < 1e-5);
    assert_eq!(
        params.mod_matrix.snapshot().slots[0].destination,
        ModDestination::Osc1Warp
    );

    // 3. Only MOD active + v1 normalized warp_mode_2 (1/3 -> B-) + "None" -> "Off" alias.
    let rec_single = Arc::new(RecordingGuiContext::default());
    let gui_single: Arc<dyn GuiContext> = rec_single.clone();
    let mut p_single = JishynPatch::default();
    p_single.version = 1;
    p_single
        .enum_names
        .insert("warp_mode_1".into(), "None".into());
    p_single.params.insert("mod_src_1".into(), 1.0); // Osc 4 (4/4)
    p_single.params.insert("mod_depth_1".into(), 0.55);
    p_single.params.insert("warp_mode_2".into(), 1.0 / 3.0); // v1 B- (index 1 of 3 steps)
    p_single.params.insert("warp_amt_2".into(), 0.35);

    p_single.apply(&params, &gui_single, &bank);
    assert_eq!(rec_single.written_label(&params, "warp_mode_1"), "Off");
    assert_eq!(rec_single.written_label(&params, "warp2_mode_1"), "FM 4");
    assert!((rec_single.written_norm(&params, "mod_depth_1") - 0.55).abs() < 1e-5);
    assert_eq!(rec_single.written_label(&params, "warp_mode_2"), "B-");
    assert!((rec_single.written_norm(&params, "warp_amt_2") - 0.35).abs() < 1e-5);
    assert_eq!(rec_single.written_label(&params, "warp2_mode_2"), "Off");
}

#[test]
fn v4_normalized_warp_modes_migrate_cleanly_to_v5_and_roundtrip_shape_modes() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());

    // 1. v4 normalized-only patch (12-variant WarpModeParam -> 11 steps) recalls exact 0..=11 variants in v5.
    let rec_v4 = Arc::new(RecordingGuiContext::default());
    let gui_v4: Arc<dyn GuiContext> = rec_v4.clone();
    let mut p_v4 = JishynPatch::default();
    p_v4.version = 4;
    p_v4.params.insert("warp_mode_1".into(), 1.0 / 11.0); // v4 BendMinus (idx 1)
    p_v4.params.insert("warp2_mode_1".into(), 4.0 / 11.0); // v4 Fm1 (idx 4)
    p_v4.params.insert("warp_mode_2".into(), 11.0 / 11.0); // v4 Rm4 (idx 11)
    p_v4.apply(&params, &gui_v4, &bank);
    assert_eq!(rec_v4.written_label(&params, "warp_mode_1"), "B-");
    assert_eq!(rec_v4.written_label(&params, "warp2_mode_1"), "FM 1");
    assert_eq!(rec_v4.written_label(&params, "warp_mode_2"), "RM 4");

    // 2. v5 JSON save/load roundtrip preserves new Shape modes.
    let mut p_v5 = JishynPatch::default();
    p_v5.version = jishyn::presets::CURRENT_PATCH_VERSION;
    p_v5.enum_names
        .insert("warp_mode_1".into(), "Linear Fold".into());
    p_v5.enum_names
        .insert("warp2_mode_1".into(), "Bitcrush".into());
    let json_v5 = serde_json::to_string(&p_v5).expect("serialize v5 patch");
    let decoded_v5: JishynPatch = serde_json::from_str(&json_v5).expect("deserialize v5 patch");
    assert_eq!(decoded_v5.version, jishyn::presets::CURRENT_PATCH_VERSION);
    let params_fresh = Arc::new(JishynPluginParams::default());
    let rec_v5 = Arc::new(RecordingGuiContext::default());
    let gui_v5: Arc<dyn GuiContext> = rec_v5.clone();
    decoded_v5.apply(&params_fresh, &gui_v5, &bank);
    assert_eq!(
        rec_v5.written_label(&params_fresh, "warp_mode_1"),
        "Linear Fold"
    );
    assert_eq!(
        rec_v5.written_label(&params_fresh, "warp2_mode_1"),
        "Bitcrush"
    );
}

#[test]
fn distortion_and_insert_defaults_are_classic_a_and_legacy_patches_preserve_explicit_values() {
    let params = Arc::new(JishynPluginParams::default());
    assert_eq!(
        params.fx_slots[0].distortion_mode.value(),
        jishyn::DistortionModeParam::ClassicA
    );
    for band in &params.fx_slots[0].mb_bands {
        assert_eq!(band.mode.value(), jishyn::DistortionModeParam::ClassicA);
    }
    for ins in &params.routing.inserts {
        assert!(!ins.enabled.value());
        assert_eq!(ins.mode.value(), jishyn::InsertModeParam::ClassicA);
    }

    // Legacy/v2 patch with explicit Tube and enabled=true, mode=Off preserves its saved values.
    let bank = Arc::new(WavetableBank::new());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui: Arc<dyn GuiContext> = rec.clone();
    let mut legacy = JishynPatch::default();
    legacy.version = 2;
    legacy
        .enum_names
        .insert("fx_dist_m_1".into(), "Tube".into());
    legacy.enum_names.insert("mb_m_1_1".into(), "Tube".into());
    legacy.params.insert("ins_enabled_1".into(), 1.0);
    legacy.enum_names.insert("ins_mode_1".into(), "Off".into());
    legacy.apply(&params, &gui, &bank);

    assert_eq!(rec.written_label(&params, "fx_dist_m_1"), "Tube");
    assert_eq!(rec.written_label(&params, "mb_m_1_1"), "Tube");
    assert!((rec.written_norm(&params, "ins_enabled_1") - 1.0).abs() < 1e-5);
    assert_eq!(rec.written_label(&params, "ins_mode_1"), "Off");

    // Pre-ins_enabled legacy patch: active ins_mode_1 without ins_enabled_1 stays enabled (1.0),
    // while Off or absent ins_mode_2 without ins_enabled_2 stays disabled (0.0).
    let rec_pre = Arc::new(RecordingGuiContext::default());
    let gui_pre: Arc<dyn GuiContext> = rec_pre.clone();
    let mut pre_ins = JishynPatch::default();
    pre_ins.version = 2;
    pre_ins
        .enum_names
        .insert("ins_mode_1".into(), "Tube".into());
    pre_ins.enum_names.insert("ins_mode_2".into(), "Off".into());
    pre_ins.apply(&params, &gui_pre, &bank);

    assert!((rec_pre.written_norm(&params, "ins_enabled_1") - 1.0).abs() < 1e-5);
    assert_eq!(rec_pre.written_label(&params, "ins_mode_1"), "Tube");
    assert!(rec_pre.written_norm(&params, "ins_enabled_2").abs() < 1e-5);
    assert_eq!(rec_pre.written_label(&params, "ins_mode_2"), "Off");
}

#[test]
fn issue_68_defaults_and_legacy_v5_dc_migration() {
    let params = Arc::new(JishynPluginParams::default());
    assert!(
        !params.dc_blocker.value(),
        "Global dc_blocker must default to false"
    );
    assert!(
        !params.master_limiter.value(),
        "Global master_limiter must default to false"
    );
    assert!(params.fx_slots[0].limiter_dc_block.value());
    assert!(params.fx_slots[0].clipper_dc_block.value());

    let bank = Arc::new(WavetableBank::new());

    // Legacy v5 patch without fx_lim_dc_*, fx_clip_dc_*, or dc_blocker resolves them to
    // legacy behavior (slot DC = false, global dc_blocker = true).
    let rec_v5 = Arc::new(RecordingGuiContext::default());
    let gui_v5: Arc<dyn GuiContext> = rec_v5.clone();
    let mut legacy_v5 = JishynPatch::default();
    legacy_v5.version = 5;
    legacy_v5
        .enum_names
        .insert("fx_type_1".into(), "Limiter".into());
    legacy_v5
        .enum_names
        .insert("bus_b_fx_type_2".into(), "Clipper".into());
    legacy_v5.apply(&params, &gui_v5, &bank);

    assert!((rec_v5.written_norm(&params, "dc_blocker") - 1.0).abs() < 1e-5);
    assert!(rec_v5.written_norm(&params, "fx_lim_dc_1").abs() < 1e-5);
    assert!(rec_v5.written_norm(&params, "bus_b_fx_clip_dc_2").abs() < 1e-5);

    // v6 patch preserves explicit true/false for fx_lim_dc_* and fx_clip_dc_*
    let rec_v6 = Arc::new(RecordingGuiContext::default());
    let gui_v6: Arc<dyn GuiContext> = rec_v6.clone();
    let mut patch_v6 = JishynPatch::default();
    patch_v6.version = 6;
    patch_v6.params.insert("dc_blocker".into(), 0.0);
    patch_v6.params.insert("fx_lim_dc_1".into(), 1.0);
    patch_v6.params.insert("bus_b_fx_clip_dc_2".into(), 0.0);
    patch_v6.apply(&params, &gui_v6, &bank);

    assert!(rec_v6.written_norm(&params, "dc_blocker").abs() < 1e-5);
    assert!((rec_v6.written_norm(&params, "fx_lim_dc_1") - 1.0).abs() < 1e-5);
    assert!(rec_v6.written_norm(&params, "bus_b_fx_clip_dc_2").abs() < 1e-5);
}

#[test]
fn legacy_v6_chorus_patch_migrates_params_and_mod_matrix() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui: Arc<dyn GuiContext> = rec.clone();

    let mut patch = JishynPatch::default();
    patch.version = 6;
    patch.enum_names.insert("fx_type_1".into(), "Chorus".into());
    patch.params.insert("fx_p1_1".into(), 0.50); // old RATE = 0.50 -> 0.50 Hz
    patch.params.insert("fx_p3_1".into(), 0.50); // old DIM = 0.5 -> 9.75 ms
    patch.params.insert("fx_p5_1".into(), 0.25); // old LOW CUT
    patch.params.insert("fx_p6_1".into(), 0.80); // old HIGH CUT
    patch.params.insert("fx_p8_1".into(), 0.95); // old FEEDBK (0..75%)

    patch.mod_matrix.slots[0].enabled = true;
    patch.mod_matrix.slots[0].source = jishyn_dsp::ModMatrixSource::Macro1;
    patch.mod_matrix.slots[0].destination = jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 4); // old LOW CUT
    patch.mod_matrix.slots[0].depth = 0.4;

    patch.mod_matrix.slots[1].enabled = true;
    patch.mod_matrix.slots[1].source = jishyn_dsp::ModMatrixSource::Macro2;
    patch.mod_matrix.slots[1].destination = jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 7); // old FEEDBK
    patch.mod_matrix.slots[1].depth = 0.3;

    patch.mod_matrix.slots[2].enabled = true;
    patch.mod_matrix.slots[2].source = jishyn_dsp::ModMatrixSource::Macro3;
    patch.mod_matrix.slots[2].destination = jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 6); // old SPREAD (removed)
    patch.mod_matrix.slots[2].depth = 0.25;

    let _ = patch.apply(&params, &gui, &bank);
    let applied_mm = params.mod_matrix.load();

    let expected_rate = (0.05 * 100.0_f32.powf(0.50) / 10.0).sqrt();
    let expected_d1 = jishyn_dsp::chorus_delay_ms_to_norm(6.5 + 0.50 * 6.5);
    let expected_d2 = jishyn_dsp::chorus_delay_ms_to_norm(6.5 + 0.50 * 7.7);
    let expected_fb = 0.95 * (0.75 / 0.95);

    assert!((rec.written_norm(&params, "fx_p1_1") - expected_rate).abs() < 1e-4);
    assert!((rec.written_norm(&params, "fx_p3_1") - expected_d1).abs() < 1e-4);
    assert!((rec.written_norm(&params, "fx_p5_1") - expected_d2).abs() < 1e-4);
    assert!((rec.written_norm(&params, "fx_p6_1") - expected_fb).abs() < 1e-4);
    assert!((rec.written_norm(&params, "fx_p7_1") - 0.25).abs() < 1e-5);
    assert!((rec.written_norm(&params, "fx_p8_1") - 0.80).abs() < 1e-5);
    assert!(rec.written_norm(&params, "fx_ch_sync_1").abs() < 1e-5);

    assert_eq!(
        applied_mm.slots[0].destination,
        jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 6)
    );
    assert_eq!(
        applied_mm.slots[1].destination,
        jishyn_dsp::ModDestination::fx_bus_slot_param(0, 0, 5)
    );
    assert!(!applied_mm.slots[2].enabled);
    assert_eq!(
        applied_mm.slots[2].source,
        jishyn_dsp::ModMatrixSource::None
    );
}

#[test]
fn legacy_v9_ott_patch_migrates_time_and_defaults_bands() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui: Arc<dyn GuiContext> = rec.clone();

    let mut patch = JishynPatch::default();
    patch.version = 9;
    patch.enum_names.insert("fx_type_1".into(), "OTT".into());
    patch.params.insert("fx_p1_1".into(), 0.80); // DEPTH unchanged
    patch.params.insert("fx_p2_1".into(), 0.75); // old TIME = 0.25 * 16^0.75 = 2.00x
    patch.params.insert("fx_p5_1".into(), 0.0); // old unused eq_params defaults
    patch.params.insert("fx_p6_1".into(), 1.0);
    patch.params.insert("fx_p9_1".into(), 0.0);

    let _ = patch.apply(&params, &gui, &bank);

    let expected_time = jishyn_dsp::ott_time_scale_to_norm(2.0);
    assert!((rec.written_norm(&params, "fx_p1_1") - 0.80).abs() < 1e-5);
    assert!(
        (rec.written_norm(&params, "fx_p2_1") - expected_time).abs() < 1e-4,
        "Expected old 2.00x TIME to remap to {expected_time}, got {}",
        rec.written_norm(&params, "fx_p2_1")
    );
    for key in ["fx_p5_1", "fx_p6_1", "fx_p7_1", "fx_p8_1", "fx_p9_1"] {
        assert!(
            (rec.written_norm(&params, key) - 0.50).abs() < 1e-5,
            "Legacy v9 OTT slot {key} must default to 0.50, got {}",
            rec.written_norm(&params, key)
        );
    }
}

#[test]
fn agents_md_and_rule_files_stay_under_truncation_limit() {
    // Keep always-on instructions lean (avoid context dilution and Antigravity's 24,000-byte per-file
    // truncation limit) and validate frontmatter on split `.agents/rules/*.md` files.
    const MAX_AGENTS_MD_BYTES: usize = 4_500;
    const MAX_RULE_FILE_BYTES: usize = 6_000;
    const MAX_ALWAYS_ON_TOTAL_BYTES: usize = 6_500;
    let root = workspace_root();

    let agents_path = root.join("AGENTS.md");
    let agents_len = std::fs::metadata(&agents_path)
        .unwrap_or_else(|e| panic!("Failed to stat {}: {e}", agents_path.display()))
        .len() as usize;
    assert!(
        agents_len <= MAX_AGENTS_MD_BYTES,
        "AGENTS.md is {agents_len} bytes (limit {MAX_AGENTS_MD_BYTES} bytes). Move domain rules to .agents/rules/*.md (trigger: glob), skills, or inline doc comments."
    );

    let mut rule_files = Vec::new();
    let rules_dir = root.join(".agents/rules");
    if let Ok(rd) = std::fs::read_dir(&rules_dir) {
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("md") {
                rule_files.push(p);
            }
        }
    }

    for expected in ["git-workflow.md", "vizia-ui.md", "dsp-rt.md"] {
        assert!(
            rule_files.iter().any(|p| p.ends_with(expected)),
            "Expected .agents/rules/{expected} to exist"
        );
    }

    let mut always_on_total = agents_len;
    for path in rule_files {
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Failed to read {}: {e}", path.display()));
        let len = content.len();
        assert!(
            len <= MAX_RULE_FILE_BYTES,
            "Rule file {} is {len} bytes (limit {MAX_RULE_FILE_BYTES} bytes). Trim or move procedural detail to a skill or doc.",
            path.display()
        );

        let mut parts = content.splitn(3, "---");
        let (leading, frontmatter) = (parts.next().unwrap_or(""), parts.next());
        let fm = frontmatter.unwrap_or_else(|| {
            panic!(
                "Rule file {} must start with YAML frontmatter",
                path.display()
            )
        });
        assert!(
            leading.trim().is_empty(),
            "Rule file {} must start with YAML frontmatter",
            path.display()
        );

        let trigger = fm
            .lines()
            .find_map(|l| l.trim().strip_prefix("trigger:").map(str::trim))
            .unwrap_or_else(|| {
                panic!(
                    "Rule file {} frontmatter missing `trigger:`",
                    path.display()
                )
            });
        match trigger {
            "always_on" => always_on_total += len,
            "glob" => {
                let has_globs = fm.lines().any(|l| {
                    l.trim().starts_with("globs:") && !l.trim()["globs:".len()..].trim().is_empty()
                });
                assert!(
                    has_globs,
                    "Rule file {} has `trigger: glob` without a non-empty `globs:` field",
                    path.display()
                );
            }
            "model_decision" => {
                let has_desc = fm.lines().any(|l| {
                    l.trim().starts_with("description:")
                        && !l.trim()["description:".len()..].trim().is_empty()
                });
                assert!(
                    has_desc,
                    "Rule file {} has `trigger: model_decision` without a non-empty `description:` field",
                    path.display()
                );
            }
            "manual" => {}
            other => panic!(
                "Rule file {} has unrecognized trigger `{other}`",
                path.display()
            ),
        }
    }

    assert!(
        always_on_total <= MAX_ALWAYS_ON_TOTAL_BYTES,
        "Combined always_on rule payload is {always_on_total} bytes (limit {MAX_ALWAYS_ON_TOTAL_BYTES} bytes). Keep always-on context minimal."
    );
}

#[test]
fn pre_phaser_presets_keep_filter_modes_and_disable_inversion() {
    for fixture in ["legacy_v1.json", "current_v2.json"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(fixture);
        let mut patch = JishynPatch::load_from_file(&path).unwrap();
        if patch.version == 1 {
            patch.params.insert("flt_mode_1".into(), 1.0);
            patch.params.insert("fx_flt_m_1".into(), 11.0 / 14.0);
        } else {
            patch
                .enum_names
                .insert("fx_flt_m_1".into(), "Talk-Wah".into());
        }
        let params = Arc::new(JishynPluginParams::default());
        let rec = Arc::new(RecordingGuiContext::default());
        let gui_ctx: Arc<dyn GuiContext> = rec.clone();
        patch.apply(&params, &gui_ctx, &Arc::new(WavetableBank::new()));

        let (voice, slot) = if patch.version == 1 {
            ("Notch + Notch", "Peak")
        } else {
            ("Scream", "Talk-Wah")
        };
        assert_eq!(rec.written_label(&params, "flt_mode_1"), voice);
        assert_eq!(rec.written_label(&params, "fx_flt_m_1"), slot);
        for id in ["fx_ph_inv_1", "bus_b_fx_ph_inv_1", "bus_c_fx_ph_inv_1"] {
            assert_eq!(rec.written_norm(&params, id), 0.0);
        }
    }
}

#[test]
fn legacy_filter_aux_follows_each_stored_mode() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    for (mode, uses_aux) in [
        ("LP", false),
        ("Scream", true),
        ("Comb", true),
        ("LP + Notch", true),
        ("Phaser -", false),
    ] {
        let mut patch = JishynPatch {
            version: 11,
            ..Default::default()
        };
        patch.enum_names.insert("flt_mode_1".into(), "LP".into());
        patch.enum_names.insert("flt_mode_2".into(), mode.into());
        patch.params.insert("flt_aux_1".into(), 0.25);
        patch.plain_params.insert("flt_aux_2".into(), 0.75);
        for (idx, slot) in patch.mod_matrix.slots[..2].iter_mut().enumerate() {
            slot.destination = ModDestination::filter_aux(idx);
            slot.enabled = true;
        }
        let rec = Arc::new(RecordingGuiContext::default());
        let gui: Arc<dyn GuiContext> = rec.clone();
        patch.apply(&params, &gui, &bank);
        let mm = params.mod_matrix.snapshot();
        assert_eq!(rec.written_norm(&params, "flt_mix_1"), 0.25);
        assert_eq!(rec.written_norm(&params, "flt_aux_1"), 0.5);
        assert_eq!(mm.slots[0].destination, ModDestination::Filter1Mix);
        assert_eq!(
            rec.written_norm(&params, "flt_mix_2"),
            if uses_aux { 1. } else { 0.75 }
        );
        assert_eq!(
            rec.written_norm(&params, "flt_aux_2"),
            if uses_aux { 0.75 } else { 0.5 }
        );
        assert_eq!(
            mm.slots[1].destination,
            if uses_aux {
                ModDestination::Filter2Aux
            } else {
                ModDestination::Filter2Mix
            }
        );
    }
}

#[test]
fn filter_parameters_text_roundtrip() {
    for filter in &JishynPluginParams::default().filters {
        jishyn_ui::fx_units::assert_all_params_text_roundtrip(filter);
    }
}

#[test]
fn normalized_filter_modes_keep_their_legacy_step_counts() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    for (version, steps, last) in [(1, 11., "Peak"), (11, 17., "Phaser -")] {
        let mut patch = JishynPatch {
            version,
            ..Default::default()
        };
        patch.params.insert("flt_mode_1".into(), 8. / steps);
        patch.params.insert("flt_aux_1".into(), 0.3);
        patch.params.insert("flt_mode_2".into(), 1.);
        patch.params.insert("flt_aux_2".into(), 0.7);
        patch.params.insert("fx_flt_m_1".into(), 1.);
        let rec = Arc::new(RecordingGuiContext::default());
        let gui: Arc<dyn GuiContext> = rec.clone();
        patch.apply(&params, &gui, &bank);
        assert_eq!(rec.written_label(&params, "flt_mode_1"), "LP + Notch");
        assert_eq!(rec.written_norm(&params, "flt_aux_1"), 0.3);
        assert_eq!(rec.written_label(&params, "flt_mode_2"), last);
        assert_eq!(rec.written_norm(&params, "flt_mix_2"), 0.7);
        assert_eq!(rec.written_label(&params, "fx_flt_m_1"), last);
    }
}

#[test]
fn v13_defaults_and_legacy_gate_and_routing_recall() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    use jishyn_ui::fx_units::assert_all_params_text_roundtrip;
    assert_all_params_text_roundtrip(&params.noise);
    assert_all_params_text_roundtrip(&params.modseqs[0]);
    assert_all_params_text_roundtrip(&params.routing);
    assert_all_params_text_roundtrip(params.fx_slots[0].as_ref());
    let init = JishynPatch::capture("Init", &params);
    for i in 1..=8 {
        assert_eq!(init.enum_names[&format!("ms_play_{i}")], "Gate Loop");
        assert_eq!(init.enum_names[&format!("ms_sync_{i}")], "Step Ratio");
        assert_eq!(init.enum_names[&format!("ms_sden_{i}")], "8");
        assert_eq!(init.params[&format!("ms_smooth_{i}")], 0.);
    }
    assert_eq!(init.params["noise_stereo"], 0.);
    for version in [1, 12] {
        let mut patch = init.clone();
        patch.version = version;
        patch.params.clear();
        patch.enum_names.clear();
        patch.plain_params.clear();
        patch.params.insert("ms_play_1".into(), 1.);
        patch.params.insert("osc1_direct".into(), 1.);
        if version == 12 {
            patch.enum_names.insert("ms_play_2".into(), "1-Shot".into());
            patch.plain_params.insert("noise_direct".into(), 2.);
        }
        let rec = Arc::new(RecordingGuiContext::default());
        let gui: Arc<dyn GuiContext> = rec.clone();
        patch.apply(&params, &gui, &bank);
        for (id, label) in [
            ("ms_play_1", "PingPong"),
            ("osc1_direct", "Bus C"),
            ("ms_play_8", "Loop"),
            ("ms_sync_8", "Straight"),
            ("ms_sden_8", "16"),
        ] {
            assert_eq!(rec.written_label(&params, id), label, "{id}");
        }
        if version == 12 {
            assert_eq!(rec.written_label(&params, "ms_play_2"), "1-Shot");
            assert_eq!(rec.written_label(&params, "noise_direct"), "Bus B");
        }
        assert_eq!(rec.written_norm(&params, "ms_smooth_8"), 0.05);
        assert_eq!(rec.written_norm(&params, "noise_stereo"), 0.5);
    }
}

#[test]
fn normalized_v13_warps_and_v14_noise_warps_recall_both_slots() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    for (version, values, labels) in [
        (13, [11. / 18., 1.], ["RM 4", "Bitcrush"]),
        (14, [19. / 20., 1.], ["FM Noise", "RM Noise"]),
    ] {
        let rec = Arc::new(RecordingGuiContext::default());
        let gui: Arc<dyn GuiContext> = rec.clone();
        let mut patch = JishynPatch::default();
        patch.version = version;
        let ids = ["warp_mode_1", "warp2_mode_1"];
        for (id, value) in ids.into_iter().zip(values) {
            patch.params.insert(id.into(), value);
        }
        let json = serde_json::to_string(&patch).unwrap();
        let decoded: JishynPatch = serde_json::from_str(&json).unwrap();
        decoded.apply(&params, &gui, &bank);
        for (id, label) in ids.into_iter().zip(labels) {
            assert_eq!(rec.written_label(&params, id), label);
        }
    }
}

#[test]
fn color_slot_preset_roundtrip_and_pre_color_type_indices() {
    use jishyn_ui::fx_units::{
        ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam,
    };
    use nih_plug::prelude::{EnumParam, FloatParam, FloatRange, IntParam, IntRange};
    let mut params = JishynPluginParams::default();
    let slot = &mut params.fx_slots[0];
    slot.fx_type = EnumParam::new("Type", jishyn_dsp::FxType::Color.into());
    slot.color_mode = EnumParam::new("Mode", ColorModeParam::Resonate);
    slot.color_midi = EnumParam::new("Midi", ColorMidiModeParam::Latch);
    slot.color_res = EnumParam::new("Resolution", ColorResParam::ChordHq);
    slot.color_key = EnumParam::new("Key", ColorRootKeyParam::Cs);
    slot.color_active_mask = IntParam::new("Active", 513, IntRange::Linear { min: 0, max: 4095 });
    slot.color_suppress_mask =
        IntParam::new("Suppress", 16, IntRange::Linear { min: 0, max: 4095 });
    slot.p13 = FloatParam::new("Out", 0.75, FloatRange::Linear { min: 0., max: 1. });
    let params = Arc::new(params);
    let patch = JishynPatch::capture("Color", &params);
    let mut patch: JishynPatch =
        serde_json::from_str(&serde_json::to_string(&patch).unwrap()).unwrap();
    let params = Arc::new(JishynPluginParams::default());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui: Arc<dyn GuiContext> = rec.clone();
    let bank = Arc::new(WavetableBank::new());
    patch.apply(&params, &gui, &bank);
    for (id, label) in [
        ("fx_type_1", "Color"),
        ("fx_clr_mode_1", "Resonate"),
        ("fx_clr_midi_1", "Latch"),
        ("fx_clr_res_1", "4096 HQ"),
        ("fx_clr_key_1", "C#"),
    ] {
        assert_eq!(rec.written_label(&params, id), label);
    }
    for (id, n) in [
        ("fx_clr_act_1", 513. / 4095.),
        ("fx_clr_sup_1", 16. / 4095.),
        ("fx_p13_1", 0.75),
    ] {
        assert!((rec.written_norm(&params, id) - n).abs() < 0.00001, "{id}");
    }
    patch.version = 14;
    patch.enum_names.remove("fx_type_1");
    patch.plain_params.remove("fx_type_1");
    patch.params.insert("fx_type_1".into(), 1.);
    patch.apply(&params, &gui, &bank);
    assert_eq!(rec.written_label(&params, "fx_type_1"), "Talk-Wah");
}

#[test]
fn limiter_punch_defaults_follow_patch_version_on_all_buses() {
    let params = Arc::new(JishynPluginParams::default());
    let bank = Arc::new(WavetableBank::new());
    for (version, expected) in [(15, 1.), (16, 0.)] {
        let rec = Arc::new(RecordingGuiContext::default());
        let gui: Arc<dyn GuiContext> = rec.clone();
        let mut patch = JishynPatch::default();
        patch.version = version;
        patch
            .enum_names
            .insert("fx_type_1".into(), "Limiter".into());
        patch.plain_params.insert("bus_b_fx_type_1".into(), 12.);
        patch.params.insert("bus_c_fx_type_1".into(), 12. / 18.);
        for slot in [2, 3] {
            patch
                .enum_names
                .insert(format!("fx_type_{slot}"), "Limiter".into());
        }
        patch.params.insert("fx_p8_2".into(), 0.25);
        patch.plain_params.insert("fx_p8_3".into(), 0.75);
        patch.apply(&params, &gui, &bank);
        for id in ["fx_p8_1", "bus_b_fx_p8_1", "bus_c_fx_p8_1"] {
            assert_eq!(rec.written_norm(&params, id), expected, "{version} {id}");
        }
        assert_eq!(rec.written_norm(&params, "fx_p8_2"), 0.25);
        assert_eq!(rec.written_norm(&params, "fx_p8_3"), 0.75);
    }
}

#[test]
fn eq_patch_preserves_band_config_and_modulation_and_legacy_type_indices() {
    use jishyn_dsp::{EqPhaseMode, EqSlotConfig, FxEqBank, FxType};
    let mut p = JishynPluginParams::default();
    p.fx_slots[0].fx_type = nih_plug::prelude::EnumParam::new("Type", FxType::ParametricEq.into());
    let mut bank = FxEqBank::default();
    let mut c = EqSlotConfig {
        phase_mode: EqPhaseMode::LinearPhase,
        ..Default::default()
    };
    c.bands[15].used = true;
    c.bands[15].freq_hz = 1750.;
    c.bands[15].gain_db = 4.5;
    bank.set(0, 0, c);
    p.fx_eq_bank.store_value(bank);
    let mut matrix = p.mod_matrix.snapshot();
    for (i, slot) in matrix.slots.iter_mut().take(3).enumerate() {
        slot.source = ModMatrixSource::ModSeq1;
        slot.destination = ModDestination::fx_bus_slot_param(0, 0, 48 + i);
        slot.enabled = true;
        slot.depth = 0.25;
    }
    p.mod_matrix.store_value(matrix);
    let patch = JishynPatch::capture("EQ", &Arc::new(p));
    assert_eq!(patch.version, jishyn::presets::CURRENT_PATCH_VERSION);
    assert_eq!(patch.fx_eq_configs.len(), 1);
    let decoded: JishynPatch =
        serde_json::from_str(&serde_json::to_string(&patch).unwrap()).unwrap();
    let p = Arc::new(JishynPluginParams::default());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui: Arc<dyn GuiContext> = rec.clone();
    let wt = Arc::new(WavetableBank::new());
    decoded.apply(&p, &gui, &wt);
    assert_eq!(rec.written_label(&p, "fx_type_1"), "Parametric EQ");
    assert_eq!(p.fx_eq_bank.snapshot(), bank);
    for (i, expected) in matrix.slots.iter().take(3).enumerate() {
        assert_eq!(
            p.mod_matrix.load().slots[i].destination,
            expected.destination
        );
    }
    for (version, n, label) in [
        (1, 7. / 9., "Filter"),
        (1, 1., "Dispersion"),
        (15, 1., "Color"),
        (16, 17. / 18., "Talk-Wah"),
        (17, 1., "Parametric EQ"),
    ] {
        let mut old = JishynPatch::default();
        old.version = version;
        old.params.insert("fx_diop_s_1".into(), 0.);
        old.params.insert("fx_type_1".into(), n);
        old.apply(&p, &gui, &wt);
        assert_eq!(rec.written_label(&p, "fx_type_1"), label);
        assert_eq!(p.fx_eq_bank.snapshot(), Default::default());
    }
}

#[test]
fn comp_patch_roundtrip_and_v1_reset() {
    use jishyn_dsp::{CurveFloorDb, FxType, TransferCurvePreset};
    let mut p = JishynPluginParams::default();
    p.fx_slots[0].fx_type = nih_plug::prelude::EnumParam::new("Type", FxType::Comp.into());
    p.fx_slots[1].fx_type = nih_plug::prelude::EnumParam::new("Type", FxType::MultibandComp.into());
    p.fx_slots[1].mbc_n = nih_plug::prelude::EnumParam::new(
        "Bands",
        jishyn_ui::fx_units::params::MbBandCountParam::Four,
    );
    jishyn_ui::fx_units::assert_all_params_text_roundtrip(p.fx_slots[1].as_ref());
    let mut curves = p.fx_curve_bank.snapshot();
    curves.set(0, 0, TransferCurvePreset::Gate.to_curve(CurveFloorDb::Db60));
    let mut bands = [jishyn_dsp::MbBandSettings::default(); 5];
    for (i, b) in bands.iter_mut().enumerate() {
        b.curve = jishyn_dsp::TransferCurvePreset::ALL[i].to_curve(jishyn_dsp::CurveFloorDb::Db72);
        b.values[1] = i as f32 / 5.;
        b.solo = i == 2;
    }
    curves.set_bands(0, 1, bands);
    p.fx_curve_bank.store_value(curves.clone());
    let patch = JishynPatch::capture("Comp", &Arc::new(p));
    let decoded: JishynPatch =
        serde_json::from_slice(&serde_json::to_vec(&patch).unwrap()).unwrap();
    let p = Arc::new(JishynPluginParams::default());
    let rec = Arc::new(RecordingGuiContext::default());
    let gui: Arc<dyn GuiContext> = rec.clone();
    let wt = Arc::new(WavetableBank::new());
    decoded.apply(&p, &gui, &wt);
    assert_eq!(rec.written_label(&p, "fx_type_1"), "Comp");
    assert_eq!(rec.written_label(&p, "fx_type_2"), "MB Comp");
    assert_eq!(rec.written_label(&p, "mbc_n_2"), "4-BAND");
    assert_eq!(p.fx_curve_bank.snapshot(), curves);
    let v18: JishynPatch =
        serde_json::from_str(r#"{"version":18,"params":{"fx_type_1":1.0}}"#).unwrap();
    v18.apply(&p, &gui, &wt);
    assert_eq!(rec.written_label(&p, "fx_type_1"), "Comp");
    assert_eq!(p.fx_curve_bank.snapshot(), Default::default());
    let legacy: JishynPatch =
        serde_json::from_str(r#"{"version":1,"params":{"fx_type_1":1.0,"fx_diop_s_1":0.0}}"#)
            .unwrap();
    legacy.apply(&p, &gui, &wt);
    assert_eq!(rec.written_label(&p, "fx_type_1"), "Dispersion");
    assert_eq!(p.fx_curve_bank.snapshot(), Default::default());
}
