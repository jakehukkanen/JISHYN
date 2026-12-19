//! The X11 editor backend doesn't translate XDND into Vizia drop events.
//! Route XDND messages to an unmapped proxy so mouse events still reach Vizia.
use crate::worker::ReferenceSession;
use nih_plug::prelude::{Editor, GuiContext, ParentWindowHandle};
use std::{
    any::Any,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    wrapper::ConnectionExt as _,
};

pub(super) struct DropEditor(pub Box<dyn Editor>, pub Arc<ReferenceSession>);
impl Editor for DropEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let ParentWindowHandle::X11Window(window) = parent else {
            return self.0.spawn(parent, context);
        };
        // Identify the newly embedded editor without touching host-owned siblings.
        let previous = children(window);
        let handle = self.0.spawn(parent, context);
        let Ok(previous) = previous else {
            return handle;
        };
        let session = self.1.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::Builder::new()
            .name("shynkick-drop".into())
            .spawn(move || {
                let _ = listen(window, &previous, &session, &done);
            });
        match worker {
            Ok(worker) => Box::new((Listener(stop, worker.into()), handle)),
            Err(_) => handle,
        }
    }
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn set_scale_factor(&self, f: f32) -> bool {
        self.0.set_scale_factor(f)
    }
    fn param_value_changed(&self, id: &str, v: f32) {
        self.0.param_value_changed(id, v)
    }
    fn param_modulation_changed(&self, id: &str, v: f32) {
        self.0.param_modulation_changed(id, v)
    }
    fn param_values_changed(&self) {
        self.0.param_values_changed()
    }
}
struct Listener(Arc<AtomicBool>, Option<thread::JoinHandle<()>>);
impl Drop for Listener {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        if let Some(h) = self.1.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn children(parent: Window) -> Result<Vec<Window>> {
    let (conn, _) = x11rb::connect(None)?;
    Ok(conn.query_tree(parent)?.reply()?.children)
}
fn listen(
    parent: Window,
    previous: &[Window],
    session: &ReferenceSession,
    done: &AtomicBool,
) -> Result<()> {
    let (conn, _) = x11rb::connect(None)?;
    let tree = conn.query_tree(parent)?.reply()?;
    let Some(&editor) = tree.children.iter().rev().find(|id| !previous.contains(id)) else {
        return Ok(());
    };
    let atom =
        |s: &str| -> Result<Atom> { Ok(conn.intern_atom(false, s.as_bytes())?.reply()?.atom) };
    let aware = atom("XdndAware")?;
    let position = atom("XdndPosition")?;
    let status = atom("XdndStatus")?;
    let copy = atom("XdndActionCopy")?;
    let drop = atom("XdndDrop")?;
    let selection = atom("XdndSelection")?;
    let finished = atom("XdndFinished")?;
    let uri = atom("text/uri-list")?;
    let target = conn.generate_id()?;
    conn.create_window(
        0,
        target,
        editor,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &Default::default(),
    )?
    .check()?;
    conn.change_property32(PropMode::REPLACE, target, aware, AtomEnum::ATOM, &[5])?;
    let reply = |source, kind, words: [u32; 5]| -> Result<()> {
        let event = ClientMessageEvent::new(32, source, kind, words);
        conn.send_event(false, source, EventMask::NO_EVENT, event)?;
        Ok(())
    };
    let proxy = atom("XdndProxy")?;
    conn.change_property32(
        PropMode::REPLACE,
        target,
        proxy,
        AtomEnum::WINDOW,
        &[target],
    )?;
    conn.change_property32(
        PropMode::REPLACE,
        editor,
        proxy,
        AtomEnum::WINDOW,
        &[target],
    )?;
    conn.change_property32(PropMode::REPLACE, editor, aware, AtomEnum::ATOM, &[5])?;
    let mut pending = None;
    let mut inside = None;
    while !done.load(Ordering::Acquire) {
        while let Some(event) = conn.poll_for_event()? {
            match event {
                Event::ClientMessage(e) if e.window == editor && e.format == 32 => {
                    let [source, _, payload, ..] = e.data.as_data32();
                    if e.type_ == position {
                        let point = conn
                            .translate_coordinates(
                                tree.root,
                                editor,
                                (payload >> 16) as i16,
                                payload as i16,
                            )?
                            .reply()?;
                        let [x, y, w, h] = *session.drop_bounds.lock().unwrap();
                        let valid = (x..x + w).contains(&i32::from(point.dst_x))
                            && (y..y + h).contains(&i32::from(point.dst_y));
                        inside = valid.then_some(source);
                        reply(
                            source,
                            status,
                            [editor, 2 + valid as u32, 0, 0, if valid { copy } else { 0 }],
                        )?;
                    }
                    if e.type_ == drop
                        && inside.take() == Some(source)
                        && conn.get_selection_owner(selection)?.reply()?.owner != 0
                    {
                        pending = Some(source);
                        conn.convert_selection(target, selection, uri, uri, payload)?;
                    }
                }
                Event::SelectionNotify(e)
                    if e.requestor == target && e.selection == selection && e.target == uri =>
                {
                    if let Some(source) = pending.take() {
                        let data = conn
                            .get_property(true, target, uri, uri, 0, 16384)?
                            .reply()?;
                        let file = std::str::from_utf8(&data.value).ok().and_then(|list| {
                            list.lines()
                                .filter_map(|s| url::Url::parse(s).ok()?.to_file_path().ok())
                                .find(|p| {
                                    p.extension().is_some_and(|s| s.eq_ignore_ascii_case("wav"))
                                })
                        });
                        let accepted = file.is_some() && e.property == uri;
                        if accepted {
                            session.request(file);
                        }
                        reply(source, finished, [editor, accepted as u32, copy, 0, 0])?;
                    }
                }
                _ => {}
            }
        }
        conn.flush()?;
        thread::park_timeout(Duration::from_millis(16));
    }
    Ok(())
}
