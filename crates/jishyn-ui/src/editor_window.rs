//! Associate an embedded editor with its native parent for cursor and inspector events.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use nih_plug::prelude::{Editor, GuiContext, ParentWindowHandle};

/// Wraps a `nih-plug` [`Editor`] to capture the host-provided X11 `parent_window_id`
/// in [`Editor::spawn`] before the Vizia UI tree is built.
struct ParentWindowEditor {
    inner: Box<dyn Editor>,
    parent_window_id: Arc<AtomicU32>,
}

impl Editor for ParentWindowEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let win_id = match parent {
            ParentWindowHandle::X11Window(id) => id,
            _ => 0,
        };
        self.parent_window_id.store(win_id, Ordering::Release);
        self.inner.spawn(parent, context)
    }

    fn size(&self) -> (u32, u32) {
        self.inner.size()
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        self.inner.set_scale_factor(factor)
    }

    fn param_value_changed(&self, id: &str, normalized_value: f32) {
        self.inner.param_value_changed(id, normalized_value);
    }

    fn param_modulation_changed(&self, id: &str, modulation_offset: f32) {
        self.inner.param_modulation_changed(id, modulation_offset);
    }

    fn param_values_changed(&self) {
        self.inner.param_values_changed();
    }
}

/// Wraps an optional Vizia editor so its X11 `parent_window_id` is captured into `parent_window_id`.
pub fn wrap_editor(
    editor: Option<Box<dyn Editor>>,
    parent_window_id: Arc<AtomicU32>,
) -> Option<Box<dyn Editor>> {
    editor.map(|inner| {
        Box::new(ParentWindowEditor {
            inner,
            parent_window_id,
        }) as Box<dyn Editor>
    })
}

/// The pinned Vizia baseview backend emits SetCursor but does not apply it.
/// Keep one connection and one set of themed cursors per editor window.
#[cfg(target_os = "linux")]
pub fn install_cursor(cx: &mut nih_plug_vizia::vizia::prelude::Context, parent: &AtomicU32) {
    use nih_plug_vizia::vizia::prelude::{CursorIcon, WindowEvent};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt};

    let Ok((conn, screen)) = x11rb::connect(None) else {
        return;
    };
    let Ok(query) = conn.query_tree(parent.load(Ordering::Acquire)) else {
        return;
    };
    let Ok(tree) = query.reply() else { return };
    // Never change a host window or guess among sibling views.
    let [window] = tree.children[..] else { return };
    let Ok(db) = x11rb::resource_manager::new_from_default(&conn) else {
        return;
    };
    let Ok(cookie) = x11rb::cursor::Handle::new(&conn, screen, &db) else {
        return;
    };
    let Ok(theme) = cookie.reply() else { return };
    // Minimal X11 hosts can lack an icon theme. The core cursor font uses
    // adjacent glyphs for each shape and its mask (X11/cursorfont.h).
    let Ok(font) = conn.generate_id() else { return };
    let _ = conn.open_font(font, b"cursor");
    let load = |names: &[&str], glyph: u16| {
        for name in names {
            if let Ok(id) = theme.load_cursor(&conn, name) {
                if id != x11rb::NONE {
                    return id;
                }
            }
        }
        let Ok(id) = conn.generate_id() else {
            return x11rb::NONE;
        };
        let _ = conn.create_glyph_cursor(
            id,
            font,
            font,
            glyph,
            glyph + 1,
            0,
            0,
            0,
            u16::MAX,
            u16::MAX,
            u16::MAX,
        );
        id
    };
    let hand = load(&["pointer", "hand2"], 60);
    let grab = load(&["grab", "openhand"], 58);
    let grabbing = load(&["grabbing", "closedhand"], 52);
    let vertical = load(&["ns-resize", "sb_v_double_arrow"], 116);
    let horizontal = load(&["ew-resize", "sb_h_double_arrow"], 108);
    let text = load(&["text", "xterm"], 152);
    let _ = conn.close_font(font);
    cx.add_global_listener(move |_, event| {
        event.map(|event, _| {
            let WindowEvent::SetCursor(icon) = event else {
                return;
            };
            let cursor = match icon {
                CursorIcon::Hand => hand,
                CursorIcon::Grab => grab,
                CursorIcon::Grabbing => grabbing,
                CursorIcon::NsResize | CursorIcon::RowResize => vertical,
                CursorIcon::EwResize | CursorIcon::ColResize => horizontal,
                CursorIcon::Text => text,
                _ => x11rb::NONE,
            };
            let attrs = ChangeWindowAttributesAux::new().cursor(cursor);
            let _ = conn.change_window_attributes(window, &attrs);
            let _ = conn.flush();
        });
    });
}
