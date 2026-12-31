use std::{ffi::c_void, ptr, sync::RwLock};

use log::{info, warn};
use once_cell::sync::Lazy;

use crate::interfaces::*;

pub static I: Lazy<RwLock<Interfaces>> = Lazy::new(|| RwLock::new(Interfaces::default()));

pub struct Interfaces {
    pub client: *mut c_void,
    pub client_mode: *mut c_void,
    pub engine_client: EngineClient,
    pub entity_list: EntityList,
    pub panel: Panel,
    pub surface: Surface,
    pub debug_overlay: DebugOverlay,
    pub global_vars: *mut GlobalVars,
    pub engine_trace: EngineTrace,
    pub model_render: ModelRender,
    pub material_system: MaterialSystem,
    pub render_view: RenderView,
    pub key_values: KeyValues,
    pub model_info: ModelInfo,
    pub cvar: Cvar,
    pub game_movement: GameMovement,
    pub prediction: Prediction,
    pub move_helper: MoveHelper,
    pub input: Input,
    pub mdl_cache: MdlCache,
    pub studio_render: StudioRender,
    pub game_events: GameEvents,
    pub physics: Physics,
    pub physics_collision: PhysicsCollision,
}

unsafe impl Send for Interfaces {}
unsafe impl Sync for Interfaces {}

impl Default for Interfaces {
    fn default() -> Self {
        Interfaces {
            client: ptr::null_mut(),
            client_mode: ptr::null_mut(),
            engine_client: EngineClient::default(),
            entity_list: EntityList::default(),
            panel: Panel::default(),
            surface: Surface::default(),
            debug_overlay: DebugOverlay::default(),
            global_vars: ptr::null_mut(),
            engine_trace: EngineTrace::default(),
            model_render: ModelRender::default(),
            material_system: MaterialSystem::default(),
            render_view: RenderView::default(),
            key_values: KeyValues::default(),
            model_info: ModelInfo::default(),
            cvar: Cvar::default(),
            game_movement: GameMovement::default(),
            prediction: Prediction::default(),
            move_helper: MoveHelper::default(),
            input: Input::default(),
            mdl_cache: MdlCache::default(),
            studio_render: StudioRender::default(),
            game_events: GameEvents::default(),
            physics: Physics::default(),
            physics_collision: PhysicsCollision::default(),
        }
    }
}

impl Interfaces {
    pub fn init() -> anyhow::Result<()> {
        let client_factory = Factory::new(TFBIN_PATH, "client.so")?;
        let engine_factory = Factory::new(BIN_PATH, "engine.so")?;
        let vgui_factory = Factory::new(BIN_PATH, "vgui2.so")?;
        let surface_factory = Factory::new(BIN_PATH, "vguimatsurface.so")?;
        let material_factory = Factory::new(BIN_PATH, "materialsystem.so")?;
        let vstdlib_factory = Factory::new(BIN_PATH, "libvstdlib.so")?;
        // Only the preview outside a map needs these, carry on without
        let optional = |lib: &str, name: &str| {
            Factory::new(BIN_PATH, lib)
                .and_then(|f| f.get(name))
                .map_err(|e| warn!("{name} unavailable: {e:#}"))
                .ok()
        };

        let mut w = I.write().unwrap();
        w.client = client_factory.get("VClient017")?;
        w.engine_client = EngineClient::new(engine_factory.get("VEngineClient014")?);
        w.entity_list = EntityList::new(client_factory.get("VClientEntityList003")?);
        w.panel = Panel::new(vgui_factory.get("VGUI_Panel009")?);
        w.surface = Surface::new(surface_factory.get("VGUI_Surface030")?);
        w.debug_overlay = DebugOverlay::new(engine_factory.get("VDebugOverlay003")?);
        w.engine_trace = EngineTrace::new(engine_factory.get("EngineTraceClient003")?);
        w.model_render = ModelRender::new(engine_factory.get("VEngineModel016")?);
        w.render_view = RenderView::new(engine_factory.get("VEngineRenderView014")?);
        w.model_info = ModelInfo::new(engine_factory.get("VModelInfoClient006")?);
        w.key_values = KeyValues::new().unwrap_or_else(|e| {
            warn!("Custom materials unavailable: {e:#}");
            KeyValues::default()
        });
        w.material_system = MaterialSystem::new(material_factory.get("VMaterialSystem082")?);
        w.mdl_cache = optional("datacache.so", "MDLCache004")
            .map(MdlCache::new)
            .unwrap_or_default();
        w.studio_render = optional("studiorender.so", "VStudioRender025")
            .map(StudioRender::new)
            .unwrap_or_default();
        // Only the shot feedback needs it, carry on without
        w.game_events = optional("engine.so", "GAMEEVENTSMANAGER002")
            .map(GameEvents::new)
            .unwrap_or_default();
        // Only physics projectiles need these, carry on with the simpler flight model without
        w.physics = optional("vphysics.so", "VPhysics031")
            .map(Physics::new)
            .unwrap_or_default();
        w.physics_collision = optional("vphysics.so", "VPhysicsCollision007")
            .map(PhysicsCollision::new)
            .unwrap_or_default();
        w.cvar = Cvar::new(vstdlib_factory.get("VEngineCvar004")?);
        w.game_movement = GameMovement::new(client_factory.get("GameMovement001")?);
        w.prediction = Prediction::new(client_factory.get("VClientPrediction001")?);
        // Only movement simulation needs it, carry on without
        w.move_helper = match MoveHelper::find() {
            Ok(helper) => {
                info!("Move helper at {:p}", helper.this());
                helper
            }
            Err(e) => {
                warn!("Movement simulation unavailable: {e:#}");
                MoveHelper::default()
            }
        };
        // Only changing command numbers needs it, hooking it reports that it's missing
        w.input = Input::find().unwrap_or_default();

        /*
         * https://github.com/OthmanAba/TeamFortress2/blob/1b81dded673d49adebf4d0958e52236ecc28a956/tf2_src/game/client/cdll_client_int.cpp#L1255
         * CHLClient::HudProcessInput is just a call to g_pClientMode->ProcessInput. Globals are stored as effective addresses.
         * Effective addresses are 4 byte offsets, offset from the instruction pointer (address of next instruction).
         * Manually calculate the effective address of g_pClientMode and dereference it to get the interface.
         */
        unsafe {
            let before_add = *(w.client as *mut *mut *const c_void);
            let hud_process_input = *(before_add.add(10)) as usize;
            let eaddr = ptr::read_unaligned((hud_process_input + 0x3) as *const u32);
            let ip = hud_process_input + 0x7;
            w.client_mode = ptr::read_unaligned((ip + eaddr as usize) as *const *mut c_void);
            info!("Client mode interface at {:p}", w.client_mode);
        }

        unsafe {
            let before_add = *(w.client as *mut *mut *const c_void);
            let hud_update = *(before_add.add(11)) as usize;
            // First `mov rax, [rip+disp32]` loads gpGlobals, its position shifts between builds
            let code = std::slice::from_raw_parts(hud_update as *const u8, 0x40);
            let mov = code
                .windows(3)
                .position(|b| b == [0x48, 0x8B, 0x05])
                .ok_or_else(|| anyhow::anyhow!("gpGlobals load not found in HudUpdate"))?;
            let eaddr = ptr::read_unaligned((hud_update + mov + 3) as *const i32);
            let ip = hud_update + mov + 7;
            w.global_vars = ptr::read_unaligned(
                ip.wrapping_add_signed(eaddr as isize) as *const *mut GlobalVars
            );
            info!("Global vars interface at {:p}", w.global_vars);
        }

        if w.client_mode.is_null() {
            return Err(anyhow::anyhow!("Failed to get client mode interface"));
        }

        if w.global_vars.is_null() {
            return Err(anyhow::anyhow!("Failed to get global vars interface"));
        }

        Ok(())
    }

    pub fn client_mode() -> *mut c_void {
        I.read().unwrap().client_mode
    }

    pub fn engine_client() -> EngineClient {
        I.read().unwrap().engine_client.clone()
    }

    pub fn entity_list() -> EntityList {
        I.read().unwrap().entity_list.clone()
    }

    pub fn panel() -> Panel {
        I.read().unwrap().panel.clone()
    }

    pub fn surface() -> Surface {
        I.read().unwrap().surface.clone()
    }

    pub fn debug_overlay() -> DebugOverlay {
        I.read().unwrap().debug_overlay.clone()
    }

    pub fn global_vars() -> &'static GlobalVars {
        unsafe { &*I.read().unwrap().global_vars }
    }

    pub fn engine_trace() -> EngineTrace {
        I.read().unwrap().engine_trace.clone()
    }

    pub fn model_render() -> ModelRender {
        I.read().unwrap().model_render.clone()
    }

    pub fn material_system() -> MaterialSystem {
        I.read().unwrap().material_system.clone()
    }

    pub fn render_view() -> RenderView {
        I.read().unwrap().render_view.clone()
    }

    pub fn key_values() -> KeyValues {
        I.read().unwrap().key_values.clone()
    }

    pub fn model_info() -> ModelInfo {
        I.read().unwrap().model_info.clone()
    }

    pub fn client() -> *mut c_void {
        I.read().unwrap().client
    }

    pub fn cvar() -> Cvar {
        I.read().unwrap().cvar.clone()
    }

    pub fn game_movement() -> GameMovement {
        I.read().unwrap().game_movement.clone()
    }

    pub fn prediction() -> Prediction {
        I.read().unwrap().prediction.clone()
    }

    pub fn move_helper() -> MoveHelper {
        I.read().unwrap().move_helper.clone()
    }

    pub fn input() -> Input {
        I.read().unwrap().input.clone()
    }

    pub fn mdl_cache() -> MdlCache {
        I.read().unwrap().mdl_cache.clone()
    }

    pub fn studio_render() -> StudioRender {
        I.read().unwrap().studio_render.clone()
    }

    pub fn game_events() -> GameEvents {
        I.read().unwrap().game_events.clone()
    }

    pub fn physics() -> Physics {
        I.read().unwrap().physics.clone()
    }

    pub fn physics_collision() -> PhysicsCollision {
        I.read().unwrap().physics_collision.clone()
    }

    /// For the few values that are set around calls into the game, like frametime
    pub fn global_vars_mut() -> *mut GlobalVars {
        I.read().unwrap().global_vars
    }
}
