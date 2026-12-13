use std::ffi::CString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_keyboard_grab_v2, zwp_input_method_manager_v2, zwp_input_method_v2,
    zwp_input_popup_surface_v2,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1, zwp_virtual_keyboard_v1,
};
use xkbcommon::xkb;

use crate::config::Config;
use crate::render;
use crate::state::{Action, StateMachine, KEY_BACKSPACE};

static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn handle_signal(_: libc::c_int) {
    RUNNING.store(false, Ordering::SeqCst);
}

fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGINT, handle_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handle_signal as *const () as libc::sighandler_t);
    }
}

fn create_memfd(name: &str, bytes: &[u8]) -> OwnedFd {
    let cname = CString::new(name).unwrap();
    let fd = unsafe { libc::memfd_create(cname.as_ptr(), libc::MFD_CLOEXEC) };
    assert!(fd >= 0, "memfd_create failed");
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes).expect("write memfd failed");
    file.flush().unwrap();
    let _ = file.seek(SeekFrom::Start(0));
    OwnedFd::from(file)
}

struct PopupObjects {
    surface: wl_surface::WlSurface,
    popup: zwp_input_popup_surface_v2::ZwpInputPopupSurfaceV2,
    pool: Option<wl_shm_pool::WlShmPool>,
    buffer: Option<wl_buffer::WlBuffer>,
    last_variants: Vec<String>,
    last_selected: usize,
}

struct App {
    config: Config,
    sm: StateMachine,

    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    im_manager: Option<zwp_input_method_manager_v2::ZwpInputMethodManagerV2>,
    vk_manager: Option<zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1>,

    im: Option<zwp_input_method_v2::ZwpInputMethodV2>,
    vk: Option<zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1>,
    grab: Option<zwp_input_method_keyboard_grab_v2::ZwpInputMethodKeyboardGrabV2>,
    popup: Option<PopupObjects>,

    xkb_ctx: xkb::Context,
    xkb_state: Option<xkb::State>,

    pending_active: bool,
    active: bool,
    serial: u32,
    vk_keymap_sent: bool,
    last_event_time: u32,
    preferred_scale: i32,
}

impl App {
    fn new(config: Config) -> Self {
        let sm = StateMachine::new(&config);
        let initial_scale = if config.theme.scale > 0 {
            config.theme.scale
        } else {
            1
        };
        Self {
            config,
            sm,
            compositor: None,
            shm: None,
            seat: None,
            im_manager: None,
            vk_manager: None,
            im: None,
            vk: None,
            grab: None,
            popup: None,
            xkb_ctx: xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            xkb_state: None,
            pending_active: false,
            active: false,
            serial: 0,
            vk_keymap_sent: false,
            last_event_time: 0,
            preferred_scale: initial_scale,
        }
    }

    fn effective_scale(&self) -> i32 {
        if self.config.theme.scale > 0 {
            self.config.theme.scale
        } else {
            self.preferred_scale.max(1)
        }
    }

    fn init_im_and_vk(&mut self, qh: &QueueHandle<Self>) {
        if self.im.is_some() {
            return;
        }
        let (Some(seat), Some(im_mgr), Some(vk_mgr)) =
            (&self.seat, &self.im_manager, &self.vk_manager)
        else {
            return;
        };
        let im = im_mgr.get_input_method(seat, qh, ());
        let vk = vk_mgr.create_virtual_keyboard(seat, qh, ());
        self.im = Some(im);
        self.vk = Some(vk);
    }

    fn forward_key(&self, time: u32, key: u32, pressed: bool) {
        if self.vk_keymap_sent {
            if let Some(vk) = &self.vk {
                vk.key(time, key, if pressed { 1 } else { 0 });
            }
        }
    }

    fn commit_text(&self, text: &str) {
        if let Some(im) = &self.im {
            im.commit_string(text.to_string());
            im.commit(self.serial);
        }
    }

    fn replace_base(&self, time: u32, replacement: &str, conn: &Connection) {
        if let Some(im) = &self.im {
            self.forward_key(time, KEY_BACKSPACE, true);
            self.forward_key(time.wrapping_add(1), KEY_BACKSPACE, false);
            let _ = conn.flush();
            let delay = self.config.replace_delay();
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            im.commit_string(replacement.to_string());
            im.commit(self.serial);
        }
    }

    fn hide_popup(&mut self) {
        if let Some(p) = self.popup.take() {
            if let Some(buf) = p.buffer {
                buf.destroy();
            }
            if let Some(pool) = p.pool {
                pool.destroy();
            }
            p.popup.destroy();
            p.surface.destroy();
        }
    }

    fn show_or_update_popup(
        &mut self,
        variants: &[String],
        selected: usize,
        qh: &QueueHandle<Self>,
    ) {
        let (Some(compositor), Some(shm), Some(im)) = (&self.compositor, &self.shm, &self.im)
        else {
            return;
        };

        let scale = self.effective_scale();
        let rendered = render::render_popup(variants, selected, &self.config.theme, scale);
        let stride = rendered.width * 4;
        let size = rendered.data.len() as i32;
        let memfd = create_memfd("newchar-popup", &rendered.data);
        let pool = shm.create_pool(memfd.as_fd(), size, qh, ());
        let buffer = pool.create_buffer(
            0,
            rendered.width,
            rendered.height,
            stride,
            wl_shm::Format::Argb8888,
            qh,
            (),
        );

        if let Some(existing) = &mut self.popup {
            if let Some(old_buf) = existing.buffer.take() {
                old_buf.destroy();
            }
            if let Some(old_pool) = existing.pool.take() {
                old_pool.destroy();
            }
            existing.surface.set_buffer_scale(rendered.scale);
            existing.surface.attach(Some(&buffer), 0, 0);
            existing
                .surface
                .damage_buffer(0, 0, rendered.width, rendered.height);
            existing.surface.commit();
            existing.pool = Some(pool);
            existing.buffer = Some(buffer);
            existing.last_variants = variants.to_vec();
            existing.last_selected = selected;
        } else {
            let surface = compositor.create_surface(qh, ());
            let popup = im.get_input_popup_surface(&surface, qh, ());
            surface.set_buffer_scale(rendered.scale);
            surface.attach(Some(&buffer), 0, 0);
            surface.damage_buffer(0, 0, rendered.width, rendered.height);
            surface.commit();
            self.popup = Some(PopupObjects {
                surface,
                popup,
                pool: Some(pool),
                buffer: Some(buffer),
                last_variants: variants.to_vec(),
                last_selected: selected,
            });
        }
    }

    fn execute_actions(
        &mut self,
        actions: Vec<Action>,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        for action in actions {
            match action {
                Action::ForwardKey { time, key, pressed } => self.forward_key(time, key, pressed),
                Action::CommitText(text) => self.commit_text(&text),
                Action::ReplaceBase { time, replacement } => {
                    self.replace_base(time, &replacement, conn)
                }
                Action::ShowPopup { variants, selected } => {
                    self.show_or_update_popup(&variants, selected, qh)
                }
                Action::HidePopup => self.hide_popup(),
            }
        }
    }

    fn has_blocking_modifier(&self) -> bool {
        let Some(st) = &self.xkb_state else {
            return false;
        };
        st.mod_name_is_active(xkb::MOD_NAME_CTRL, xkb::STATE_MODS_EFFECTIVE)
            || st.mod_name_is_active(xkb::MOD_NAME_ALT, xkb::STATE_MODS_EFFECTIVE)
            || st.mod_name_is_active(xkb::MOD_NAME_LOGO, xkb::STATE_MODS_EFFECTIVE)
    }

    fn key_to_char(&self, key: u32) -> Option<char> {
        let st = self.xkb_state.as_ref()?;
        let s = st.key_get_utf8(xkb::Keycode::new(key + 8));
        let mut chars = s.chars();
        let ch = chars.next()?;
        if chars.next().is_none() {
            Some(ch)
        } else {
            None
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind(name, version.min(7), qh, ()));
                }
                "zwp_input_method_manager_v2" => {
                    state.im_manager = Some(registry.bind(name, 1, qh, ()));
                }
                "zwp_virtual_keyboard_manager_v1" => {
                    state.vk_manager = Some(registry.bind(name, 1, qh, ()));
                }
                _ => {}
            }
            state.init_im_and_vk(qh);
        }
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for App {
    fn event(
        state: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = event {
            if factor > 0 && factor != state.preferred_scale {
                state.preferred_scale = factor;
                if state.config.theme.scale == 0 {
                    if let Some((variants, selected)) = state
                        .popup
                        .as_ref()
                        .map(|p| (p.last_variants.clone(), p.last_selected))
                    {
                        state.show_or_update_popup(&variants, selected, qh);
                    }
                }
            }
        }
    }
}

impl Dispatch<zwp_input_method_v2::ZwpInputMethodV2, ()> for App {
    fn event(
        state: &mut Self,
        im: &zwp_input_method_v2::ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v2::Event::Activate => {
                state.pending_active = true;
            }
            zwp_input_method_v2::Event::Deactivate => {
                state.pending_active = false;
            }
            zwp_input_method_v2::Event::Done => {
                state.serial = state.serial.wrapping_add(1);
                if state.pending_active && !state.active {
                    state.active = true;
                    state.grab = Some(im.grab_keyboard(qh, ()));
                } else if !state.pending_active && state.active {
                    state.active = false;
                    let actions = state.sm.reset();
                    state.execute_actions(actions, conn, qh);
                    if let Some(grab) = state.grab.take() {
                        grab.release();
                    }
                }
            }
            zwp_input_method_v2::Event::Unavailable => {
                eprintln!("[newchar] Error: another input method is already active on this seat.");
                std::process::exit(1);
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_input_method_keyboard_grab_v2::ZwpInputMethodKeyboardGrabV2, ()> for App {
    fn event(
        state: &mut Self,
        _: &zwp_input_method_keyboard_grab_v2::ZwpInputMethodKeyboardGrabV2,
        event: zwp_input_method_keyboard_grab_v2::Event,
        _: &(),
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_keyboard_grab_v2::Event::Keymap { format, fd, size } => {
                let mut file = File::from(fd);
                let _ = file.seek(SeekFrom::Start(0));
                let mut buf = vec![0u8; size as usize];
                match file.read_exact(&mut buf) {
                    Ok(()) => {
                        let keymap_str = String::from_utf8_lossy(&buf)
                            .trim_end_matches('\0')
                            .to_string();
                        if let Some(km) = xkb::Keymap::new_from_string(
                            &state.xkb_ctx,
                            keymap_str,
                            xkb::KEYMAP_FORMAT_TEXT_V1,
                            xkb::KEYMAP_COMPILE_NO_FLAGS,
                        ) {
                            state.xkb_state = Some(xkb::State::new(&km));
                        }
                        if let Some(vk) = &state.vk {
                            let fwd_fd = create_memfd("newchar-keymap", &buf);
                            let fmt_u32 = match format {
                                WEnum::Value(f) => f as u32,
                                WEnum::Unknown(v) => v,
                            };
                            vk.keymap(fmt_u32, fwd_fd.as_fd(), size);
                            state.vk_keymap_sent = true;
                        }
                    }
                    Err(e) => {
                        eprintln!("[newchar] Warning: failed to read keymap fd: {e}");
                    }
                }
            }
            zwp_input_method_keyboard_grab_v2::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(xkb_st) = &mut state.xkb_state {
                    xkb_st.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                }
                if state.vk_keymap_sent {
                    if let Some(vk) = &state.vk {
                        vk.modifiers(mods_depressed, mods_latched, mods_locked, group);
                    }
                }
            }
            zwp_input_method_keyboard_grab_v2::Event::Key {
                time, key, state: ks, ..
            } => {
                state.last_event_time = time;
                let pressed = matches!(ks, WEnum::Value(wl_keyboard::KeyState::Pressed));
                let resolved_char = if pressed {
                    state.key_to_char(key)
                } else {
                    None
                };
                let blocking = state.has_blocking_modifier();
                let actions = state.sm.handle_key(
                    time,
                    key,
                    pressed,
                    resolved_char,
                    blocking,
                    &state.config,
                    Instant::now(),
                );
                state.execute_actions(actions, conn, qh);
            }
            _ => {}
        }
    }
}

macro_rules! noop_dispatch {
    ($($ty:ty),*) => {
        $(
            impl Dispatch<$ty, ()> for App {
                fn event(
                    _: &mut Self,
                    _: &$ty,
                    _: <$ty as wayland_client::Proxy>::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {}
            }
        )*
    };
}

noop_dispatch!(
    wl_compositor::WlCompositor,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_buffer::WlBuffer,
    wl_seat::WlSeat,
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    zwp_input_popup_surface_v2::ZwpInputPopupSurfaceV2
);

pub fn run(config: Config) -> Result<(), String> {
    install_signal_handlers();

    let conn = Connection::connect_to_env()
        .map_err(|e| format!("Failed to connect to Wayland display: {e}"))?;
    let display = conn.display();
    let mut event_queue = conn.new_event_queue::<App>();
    let qh = event_queue.handle();

    let _registry = display.get_registry(&qh, ());
    let mut app = App::new(config);

    event_queue
        .roundtrip(&mut app)
        .map_err(|e| format!("Wayland initial roundtrip failed: {e}"))?;

    if app.im.is_none() {
        return Err(
            "Compositor does not expose zwp_input_method_v2 + zwp_virtual_keyboard_v1".into(),
        );
    }

    eprintln!(
        "[newchar] Running (hold={}ms, auto_commit_single={})",
        app.config.general.hold_ms, app.config.general.auto_commit_single
    );

    let wl_fd = conn.as_fd().as_raw_fd();

    while RUNNING.load(Ordering::SeqCst) {
        if let Err(e) = event_queue.dispatch_pending(&mut app) {
            return Err(format!("Wayland dispatch error: {e}"));
        }

        let timer_actions = app.sm.check_timer(Instant::now(), app.last_event_time);
        app.execute_actions(timer_actions, &conn, &qh);

        if let Err(e) = conn.flush() {
            return Err(format!("Wayland flush error: {e}"));
        }

        if let Some(guard) = conn.prepare_read() {
            let timeout = app.sm.poll_timeout_ms(Instant::now());
            let mut pfd = libc::pollfd {
                fd: wl_fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ret = unsafe { libc::poll(&mut pfd, 1, timeout) };
            if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let _ = guard.read();
            } else {
                drop(guard);
            }
        }
    }

    // Clean shutdown
    app.hide_popup();
    if let Some(grab) = app.grab.take() {
        grab.release();
    }
    let _ = conn.flush();
    eprintln!("[newchar] Stopped cleanly.");
    Ok(())
}
