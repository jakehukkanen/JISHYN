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
                session.drop_hover.store(false, Ordering::Release);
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
    let leave = atom("XdndLeave")?;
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
                    if e.type_ == leave || e.type_ == drop {
                        session.drop_hover.store(false, Ordering::Release);
                        if e.type_ == leave {
                            inside = None;
                        }
                    }
                    if e.type_ == position {
                        let point = conn
                            .translate_coordinates(
                                tree.root,
                                editor,
                                (payload >> 16) as i16,
                                payload as i16,
                            )?
                            .reply()?;
                        let valid =
                            session
                                .drop_bounds
                                .lock()
                                .unwrap()
                                .iter()
                                .any(|&[x, y, w, h]| {
                                    (x..x + w).contains(&i32::from(point.dst_x))
                                        && (y..y + h).contains(&i32::from(point.dst_y))
                                });
                        session.drop_hover.store(valid, Ordering::Release);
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

// Act as an XDND copy source. The editor owns the mouse grab, so query the
// root pointer independently and serve the URI until the recipient finishes.
pub(crate) fn drag_file(path: &std::path::Path) -> Result<bool> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let atom =
        |s: &str| -> Result<Atom> { Ok(conn.intern_atom(false, s.as_bytes())?.reply()?.atom) };
    let aware = atom("XdndAware")?;
    let enter = atom("XdndEnter")?;
    let leave = atom("XdndLeave")?;
    let position = atom("XdndPosition")?;
    let status = atom("XdndStatus")?;
    let copy = atom("XdndActionCopy")?;
    let drop_atom = atom("XdndDrop")?;
    let selection = atom("XdndSelection")?;
    let finished = atom("XdndFinished")?;
    let uri = atom("text/uri-list")?;
    let data = format!(
        "{}\r\n",
        url::Url::from_file_path(path).map_err(|_| "Invalid export path")?
    );
    let source = conn.generate_id()?;
    conn.create_window(
        0,
        source,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &Default::default(),
    )?;
    if !conn
        .query_pointer(root)?
        .reply()?
        .mask
        .contains(KeyButMask::BUTTON1)
    {
        return Ok(false);
    }
    conn.set_selection_owner(source, selection, x11rb::CURRENT_TIME)?;
    let send = |target, kind, words: [u32; 5]| -> Result<()> {
        conn.send_event(
            false,
            target,
            EventMask::NO_EVENT,
            ClientMessageEvent::new(32, target, kind, words),
        )?;
        Ok(())
    };
    let mut target = 0;
    let mut accepted = false;
    let mut dropped = false;
    let mut served = false;
    let mut deadline = std::time::Instant::now() + Duration::from_secs(60);
    while std::time::Instant::now() < deadline {
        while let Some(event) = conn.poll_for_event()? {
            match event {
                Event::ClientMessage(e) if e.data.as_data32()[0] == target => {
                    if e.type_ == status {
                        accepted = e.data.as_data32()[1] & 1 != 0;
                    }
                    if e.type_ == finished && dropped {
                        return Ok(served);
                    }
                }
                Event::SelectionRequest(e) if e.selection == selection => {
                    let mut property = 0;
                    if e.target == uri && dropped {
                        property = if e.property == 0 { uri } else { e.property };
                        conn.change_property8(
                            PropMode::REPLACE,
                            e.requestor,
                            property,
                            uri,
                            data.as_bytes(),
                        )?;
                        served = true;
                    }
                    conn.send_event(
                        false,
                        e.requestor,
                        EventMask::NO_EVENT,
                        SelectionNotifyEvent {
                            response_type: SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: e.time,
                            requestor: e.requestor,
                            selection,
                            target: e.target,
                            property,
                        },
                    )?;
                }
                Event::SelectionClear(_) => return Ok(served),
                _ => {}
            }
        }
        if !dropped {
            let p = conn.query_pointer(root)?.reply()?;
            let mut child = p.child;
            let mut next = 0;
            while child != 0 {
                let prop = conn
                    .get_property(false, child, aware, AtomEnum::ATOM, 0, 1)?
                    .reply()?;
                if prop.value_len > 0 {
                    next = child;
                }
                child = conn.query_pointer(child)?.reply()?.child;
            }
            if target != next {
                if target != 0 {
                    send(target, leave, [source, 0, 0, 0, 0])?;
                }
                target = next;
                accepted = false;
                if target != 0 {
                    send(target, enter, [source, 5 << 24, uri, 0, 0])?;
                }
            }
            if !p.mask.contains(KeyButMask::BUTTON1) {
                if !accepted {
                    if target != 0 {
                        send(target, leave, [source, 0, 0, 0, 0])?;
                        conn.flush()?;
                    }
                    return Ok(false);
                }
                send(target, drop_atom, [source, 0, 0, 0, 0])?;
                dropped = true;
                deadline = std::time::Instant::now() + Duration::from_secs(5);
            } else if target != 0 {
                let xy = ((p.root_x as u32) << 16) | u32::from(p.root_y as u16);
                send(target, position, [source, 0, xy, 0, copy])?;
            }
        }
        conn.flush()?;
        thread::sleep(Duration::from_millis(16));
    }
    Ok(served)
}
