use std::path::PathBuf;
use std::sync::Arc;

use j_chorus::editor::{build_chorus_ui, chorus_window_size};
use j_chorus::JChorusPlugin;
use jishyn_ui::preview::render_ui_to_png;
use jishyn_ui::theme;
use jishyn_ui::NoopGuiContext;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut out_path = PathBuf::from("target/previews/j-chorus-100.png");
    let mut theme_name = "Studio Amber".to_string();
    let mut scale_pct: u32 = 100;
    let mut initial_tab: u8 = 0;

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
            "--tab" => {
                if let Some(t) = args.next() {
                    initial_tab = t.parse().unwrap_or(0);
                }
            }
            _ => {}
        }
    }

    let plugin = JChorusPlugin::default();

    let (w, h) = chorus_window_size();
    let scale = (scale_pct as f64) / 100.0;
    let pal = theme::find_theme_by_name(&theme_name);
    let params = plugin.params.clone();
    let gui_ctx = Arc::new(NoopGuiContext);

    render_ui_to_png(w, h, scale, &out_path, move |cx| {
        build_chorus_ui(cx, params, gui_ctx, pal, scale_pct, initial_tab, false);
    })?;

    println!(
        "Rendered {} ({}x{} @ {}%, tab={})",
        out_path.display(),
        w,
        h,
        scale_pct,
        initial_tab
    );
    Ok(())
}
