use std::path::PathBuf;
use std::sync::Arc;

use j_convolution::JConvolutionPlugin;
use j_convolution::editor::{build_convolution_ui, convolution_window_size};
use jishyn_dsp::{ImpulseChannels, PreparedImpulse, RawImpulse};
use jishyn_ui::NoopGuiContext;
use jishyn_ui::preview::render_ui_to_png;
use jishyn_ui::theme;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut out_path = PathBuf::from("target/previews/j-convolution-100.png");
    let mut theme_name = "Studio Amber".to_string();
    let mut scale_pct: u32 = 100;
    let mut eq_tab = false;
    let mut demo_ir = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" | "--render-preview" => {
                if let Some(p) = args.next() {
                    out_path = PathBuf::from(p);
                }
            }
            "--theme" => {
                if let Some(t) = args.next() {
                    theme_name = t;
                }
            }
            "--scale" => {
                if let Some(s) = args.next() {
                    scale_pct = s.parse().unwrap_or(100);
                }
            }
            "--eq" => eq_tab = true,
            "--demo-ir" => demo_ir = true,
            _ => {}
        }
    }

    let plugin = JConvolutionPlugin::default();
    if demo_ir {
        let sr = 48_000.0;
        let len = (sr * 2.2) as usize;
        let mut l = vec![0.0_f32; len];
        let mut r = vec![0.0_f32; len];
        for i in 0..len {
            let t = i as f32 / len as f32;
            let env = (-4.5 * t).exp();
            l[i] = env * ((i as f32 * 0.17).sin() * 0.7 + (i as f32 * 0.43).cos() * 0.3);
            r[i] = env * ((i as f32 * 0.23 + 0.5).cos() * 0.7 + (i as f32 * 0.37).sin() * 0.3);
        }
        let raw = RawImpulse::from_channels("ConcertHall", sr, ImpulseChannels::Stereo, vec![l, r]);
        let ir = PreparedImpulse::prepare(&raw, sr, 0.5, 0.75, false, true);
        plugin.conv_bank.set_slot_impulse(0, Some(Arc::new(ir)));
    }

    let (w, h) = convolution_window_size();
    let scale = (scale_pct as f64) / 100.0;
    let pal = theme::find_theme_by_name(&theme_name);
    let params = plugin.params.clone();
    let conv_bank = plugin.conv_bank.clone();
    let scope_ring = plugin.scope_ring.clone();
    let gui_ctx = Arc::new(NoopGuiContext);

    render_ui_to_png(w, h, scale, &out_path, move |cx| {
        build_convolution_ui(
            cx, params, gui_ctx, conv_bank, scope_ring, pal, scale_pct, eq_tab, false,
        );
    })?;

    println!(
        "Rendered {} ({}x{} @ {}%, eq={}, demo_ir={})",
        out_path.display(),
        w,
        h,
        scale_pct,
        eq_tab,
        demo_ir
    );
    Ok(())
}
