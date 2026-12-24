//! Wayland application: one `Overlay` layer surface per output.
//!
//! Surfaces are created after an initial roundtrip so `OutputState`
//! knows the outputs, are only drawn after the compositor's
//! `configure`, and are polled every [`POLL_INTERVAL`]. Drawing uses a
//! software `shm` slot pool; no GPU is involved.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    backend::WaylandError,
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
};

use crate::battery;
use crate::config::{Config, Position};
use crate::render;

/// How often the battery is re-read.
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// True only for a benign `WouldBlock` (`EAGAIN`) socket-read error.
///
/// The Wayland socket is non-blocking, so `read()` reports
/// `WouldBlock` when no events are available. Every other error is
/// real and must be warned about by the caller.
fn is_benign_socket_read_error(err: &WaylandError) -> bool {
    matches!(err, WaylandError::Io(e) if e.kind() == ErrorKind::WouldBlock)
}

/// A layer surface for one output, plus its last compositor geometry.
struct Bar {
    layer: LayerSurface,
    /// Requested logical size; `configure` may refine it.
    logical_width: u32,
    logical_height: u32,
    /// Output scale factor; buffer pixels are logical size times this.
    scale: u32,
    /// True once the compositor has answered with a `configure`.
    configured: bool,
    /// True while a buffer is mapped (hidden bars are unmapped).
    visible: bool,
}

struct App {
    registry_state: RegistryState,
    output_state: OutputState,
    shm: Shm,
    compositor: CompositorState,
    layer_shell: LayerShell,
    pool: SlotPool,
    config: Config,
    bars: HashMap<wl_output::WlOutput, Bar>,
    last_percentage: Option<u8>,
    next_poll: Instant,
}

/// Runs the Wayland event loop until the compositor disconnects.
///
/// Returns an error (reported by `main`) when no Wayland display is
/// available or a required protocol is missing.
pub fn run(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    eprintln!(
        "batterybar: starting: position={}, height={}px, battery_path={}",
        config.position,
        config.height,
        config.battery_path.as_deref().map_or_else(
            || "(auto-detect)".to_owned(),
            |path| path.display().to_string()
        )
    );
    let conn = Connection::connect_to_env()
        .map_err(|err| format!("cannot connect to Wayland display: {err}"))?;
    eprintln!("batterybar: connected to Wayland display");
    let (globals, mut event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();

    let compositor =
        CompositorState::bind(&globals, &qh).map_err(|_| "wl_compositor is not available")?;
    let layer_shell =
        LayerShell::bind(&globals, &qh).map_err(|_| "zwlr_layer_shell_v1 is not available")?;
    let shm = Shm::bind(&globals, &qh).map_err(|_| "wl_shm is not available")?;

    let pool = SlotPool::new(1024 * 16 * 4, &shm).map_err(|err| format!("shm pool: {err}"))?;
    eprintln!("batterybar: bound wl_compositor, zwlr_layer_shell_v1 and wl_shm");

    let mut app = App {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        shm,
        compositor,
        layer_shell,
        pool,
        config,
        bars: HashMap::new(),
        last_percentage: None,
        next_poll: Instant::now(),
    };

    // Populate OutputState, then create a bar for every known output.
    event_queue.roundtrip(&mut app)?;
    let outputs: Vec<wl_output::WlOutput> = app.output_state.outputs().collect();
    eprintln!("batterybar: found {} output(s)", outputs.len());
    for output in outputs {
        app.create_bar(&qh, output);
    }

    let mut had_bars = false;
    loop {
        // `dispatch_pending` alone never reads the Wayland socket, so
        // `configure` events would never arrive. Poll the socket fd
        // until the next battery poll, then read and dispatch.
        event_queue.flush()?;
        let timeout = app.next_poll.saturating_duration_since(Instant::now());
        if let Some(guard) = event_queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pfd, 1, timeout.as_millis() as libc::c_int) };
            if ready > 0 && pfd.revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP) != 0 {
                // `read()` only reads the socket into the pending
                // queue; handlers run in the `dispatch_pending` below.
                // `POLLERR`/`POLLHUP` still attempt a read so their
                // errors surface, instead of spinning on a hung-up
                // fd. A `WouldBlock` error means the fd went quiet;
                // it is benign and silently retried next iteration.
                if let Err(err) = guard.read()
                    && !is_benign_socket_read_error(&err)
                {
                    eprintln!("batterybar: warning: socket read failed: {err}");
                }
            }
            // On timeout the guard is dropped, cancelling the read.
        }
        let dispatched = event_queue.dispatch_pending(&mut app)?;
        if dispatched > 0 {
            eprintln!("batterybar: dispatched {dispatched} event(s)");
        }
        had_bars |= !app.bars.is_empty();
        if had_bars && app.bars.is_empty() {
            eprintln!("batterybar: all outputs gone, exiting");
            break Ok(());
        }
        if Instant::now() >= app.next_poll {
            app.poll_battery();
            app.next_poll = Instant::now() + POLL_INTERVAL;
        }
    }
}

impl App {
    fn anchor(&self) -> Anchor {
        match self.config.position {
            Position::Top => Anchor::TOP,
            Position::Bottom => Anchor::BOTTOM,
        }
    }

    /// Logical output width and scale factor for `output`.
    ///
    /// `wl_output` mode dimensions are physical pixels, so the fallback
    /// divides them by the scale factor to get logical size. The bar
    /// height always comes from `config.height`, never from the output.
    fn logical_geometry(&self, output: &wl_output::WlOutput) -> (u32, u32) {
        if let Some(info) = self.output_state.info(output) {
            let scale = info.scale_factor.max(1) as u32;
            let width =
                info.logical_size
                    .map(|(w, _)| w.max(1) as u32)
                    .or_else(|| {
                        info.modes.iter().find(|mode| mode.current).map(|mode| {
                            (mode.dimensions.0 / info.scale_factor.max(1)).max(1) as u32
                        })
                    })
                    .unwrap_or(1920);
            (width, scale)
        } else {
            (1920, 1)
        }
    }

    fn create_bar(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.bars.contains_key(&output) {
            return;
        }
        let (logical_width, scale) = self.logical_geometry(&output);
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("batterybar"),
            Some(&output),
        );
        let anchor_name = match self.anchor() {
            Anchor::TOP => "top",
            Anchor::BOTTOM => "bottom",
            _ => "unknown",
        };
        eprintln!(
            "batterybar: creating overlay bar: {logical_width}x{} @ scale {scale}, anchor {anchor_name}",
            self.config.height
        );
        layer.set_anchor(self.anchor());
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // Exclusive zone -1 (DontCare) places the surface against the
        // full output rect, ignoring space reserved by other layer
        // surfaces (e.g. Cosmic's panel). Zone 0 would position the
        // bar below the panel's exclusive zone instead of at y=0.
        // It still reserves no space for underlying windows.
        layer.set_exclusive_zone(-1);
        layer.set_size(logical_width, self.config.height);
        let _ = <LayerSurface as WaylandSurface>::set_buffer_scale(&layer, scale);
        // Initial commit with no buffer triggers the first `configure`.
        layer.commit();

        self.bars.insert(
            output,
            Bar {
                layer,
                logical_width,
                logical_height: self.config.height,
                scale,
                configured: false,
                visible: false,
            },
        );
    }

    fn poll_battery(&mut self) {
        match battery::read_percentage_auto(self.config.battery_path.as_deref()) {
            Ok(percentage) => {
                if render::needs_redraw(self.last_percentage, percentage) {
                    eprintln!(
                        "batterybar: battery {} = {percentage}%",
                        battery::resolve_path(
                            self.config.battery_path.as_deref(),
                            std::path::Path::new(battery::SYSFS_ROOT)
                        )
                        .map_or_else(
                            |_| "(unknown)".to_owned(),
                            |path| path.display().to_string()
                        )
                    );
                    if self.draw_all(percentage) {
                        self.last_percentage = Some(percentage);
                    } else {
                        eprintln!("batterybar: warning: draw failed, will retry");
                    }
                }
            }
            Err(err) => {
                eprintln!("batterybar: warning: {err}; hiding bar");
                // Forget the last good value so the next successful read
                // redraws even if the percentage is unchanged.
                self.last_percentage = None;
                self.hide_all();
            }
        }
    }

    /// Draws every configured bar; returns `false` unless all
    /// configured bars succeeded, so the caller keeps the previous
    /// percentage and retries.
    fn draw_all(&mut self, percentage: u8) -> bool {
        // Collect first: drawing needs `&mut self.pool`, not `&mut self.bars`.
        let keys: Vec<wl_output::WlOutput> = self
            .bars
            .iter()
            .filter(|(_, bar)| bar.configured)
            .map(|(output, _)| output.clone())
            .collect();
        keys.iter().all(|output| {
            self.bars
                .get_mut(output)
                .is_some_and(|bar| Self::draw_bar(&mut self.pool, bar, percentage))
        })
    }

    fn draw_bar(pool: &mut SlotPool, bar: &mut Bar, percentage: u8) -> bool {
        let width = bar.logical_width.saturating_mul(bar.scale);
        let height = bar.logical_height.saturating_mul(bar.scale);
        if width == 0 || height == 0 {
            return false;
        }
        let stride = width as usize * 4;
        let Ok((buffer, canvas)) = pool.create_buffer(
            width as i32,
            height as i32,
            stride as i32,
            wl_shm::Format::Argb8888,
        ) else {
            eprintln!("batterybar: warning: shm buffer creation failed for {width}x{height}");
            return false;
        };
        render::draw(canvas, width, height, stride, percentage);
        eprintln!("batterybar: drew bar {width}x{height} at {percentage}%");
        bar.layer
            .wl_surface()
            .damage_buffer(0, 0, width as i32, height as i32);
        if buffer.attach_to(bar.layer.wl_surface()).is_err() {
            return false;
        }
        bar.layer.commit();
        bar.visible = true;
        true
    }

    fn hide_all(&mut self) {
        for bar in self.bars.values_mut() {
            if bar.visible {
                // Committing with no attached buffer unmaps the surface.
                bar.layer.wl_surface().attach(None, 0, 0);
                bar.layer.commit();
                bar.visible = false;
            }
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        for bar in self.bars.values_mut() {
            if bar.layer.wl_surface() == surface {
                bar.scale = new_factor.max(1) as u32;
                let _ = <LayerSurface as WaylandSurface>::set_buffer_scale(&bar.layer, bar.scale);
                // Redraw at the new buffer size instead of re-presenting
                // a stale, wrongly-sized buffer.
                if bar.configured
                    && let Some(percentage) = self.last_percentage
                    && !Self::draw_bar(&mut self.pool, bar, percentage)
                {
                    self.last_percentage = None;
                }
            }
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.create_bar(qh, output);
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        // A mode/scale change does not guarantee a layer `configure`,
        // so refresh geometry here and redraw at the new size.
        let Some((width, scale)) = self
            .output_state
            .info(&output)
            .map(|_| self.logical_geometry(&output))
        else {
            return;
        };
        if let Some(bar) = self.bars.get_mut(&output) {
            bar.logical_width = width;
            bar.scale = scale;
            let _ = <LayerSurface as WaylandSurface>::set_buffer_scale(&bar.layer, scale);
            bar.layer.set_size(width, self.config.height);
            if bar.configured
                && let Some(percentage) = self.last_percentage
                && !Self::draw_bar(&mut self.pool, bar, percentage)
            {
                // Force a retry on the next poll.
                self.last_percentage = None;
            }
        }
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        eprintln!("batterybar: output destroyed");
        self.bars.remove(&output);
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        eprintln!("batterybar: layer surface closed");
        self.bars
            .retain(|_, bar| bar.layer.wl_surface() != layer.wl_surface());
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        // `new_size` is in surface-local (logical) coordinates; a zero
        // dimension means the compositor imposes no constraint.
        let Some(bar) = self
            .bars
            .values_mut()
            .find(|bar| bar.layer.wl_surface() == layer.wl_surface())
        else {
            return;
        };
        if configure.new_size.0 > 0 {
            bar.logical_width = configure.new_size.0;
        }
        // Height stays config.height: the compositor echoes the
        // requested size, so adopting new_size.1 would only undo that.
        bar.logical_height = self.config.height;
        bar.configured = true;
        eprintln!(
            "batterybar: configure received: {}x{} @ scale {}",
            bar.logical_width, bar.logical_height, bar.scale
        );
        if let Some(percentage) = self.last_percentage {
            Self::draw_bar(&mut self.pool, bar, percentage);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_layer!(App);
delegate_registry!(App);

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_benign_socket_read_error_would_block() {
        let err = WaylandError::Io(std::io::Error::new(ErrorKind::WouldBlock, "no events"));
        assert!(is_benign_socket_read_error(&err));
    }

    #[test]
    fn is_benign_socket_read_error_other_io() {
        let err = WaylandError::Io(std::io::Error::new(ErrorKind::BrokenPipe, "gone"));
        assert!(!is_benign_socket_read_error(&err));
    }

    #[test]
    fn is_benign_socket_read_error_protocol() {
        let err = WaylandError::Protocol(wayland_client::backend::protocol::ProtocolError {
            code: 0,
            object_id: 0,
            object_interface: String::new(),
            message: String::new(),
        });
        assert!(!is_benign_socket_read_error(&err));
    }
}
