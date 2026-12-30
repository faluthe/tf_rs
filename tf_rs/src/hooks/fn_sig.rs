use anyhow::{Result, anyhow};
use std::{ffi::c_void, fmt, mem};

use crate::types::{BfRead, Matrix3x4, ModelRenderInfo, UserCmd, ViewSetup};

#[derive(Copy, Clone)]
pub enum FnSig {
    CreateMove(extern "C" fn(*mut c_void, f32, *mut UserCmd) -> i64),
    PaintTraverse(extern "C" fn(*mut c_void, *mut c_void, i8, i8) -> i64),
    OverrideView(extern "C" fn(*mut c_void, *mut ViewSetup)),
    DoPostScreenSpaceEffects(extern "C" fn(*mut c_void, *const ViewSetup) -> bool),
    DrawModelExecute(
        extern "C" fn(*mut c_void, *mut c_void, *const ModelRenderInfo, *mut Matrix3x4),
    ),
    FrameStageNotify(extern "C" fn(*mut c_void, i32)),
    DispatchUserMessage(extern "C" fn(*mut c_void, i32, *mut BfRead) -> bool),
    SendDatagram(extern "C" fn(*mut c_void, *mut c_void) -> i32),
    InputCreateMove(extern "C" fn(*mut c_void, i32, f32, bool)),
    GetUserCmd(extern "C" fn(*mut c_void, i32) -> *mut UserCmd),
    RunCommand(extern "C" fn(*mut c_void, *mut c_void, *mut UserCmd, *mut c_void)),
    PollEvent(extern "C" fn(*mut c_void) -> i32),
    SwapWindow(extern "C" fn(*mut c_void) -> i32),
    None,
}

impl fmt::Pointer for FnSig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FnSig::CreateMove(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::PaintTraverse(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::OverrideView(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::DoPostScreenSpaceEffects(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::DrawModelExecute(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::FrameStageNotify(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::DispatchUserMessage(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::SendDatagram(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::InputCreateMove(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::GetUserCmd(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::RunCommand(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::PollEvent(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::SwapWindow(func) => write!(f, "{:p}", *func as *const c_void),
            FnSig::None => write!(f, "None"),
        }
    }
}

impl FnSig {
    pub fn call_create_move(
        &self,
        this: *mut c_void,
        sample_time: f32,
        cmd: *mut UserCmd,
    ) -> Result<i64> {
        match self {
            FnSig::CreateMove(f) => Ok(f(this, sample_time, cmd)),
            _ => Err(anyhow!("Invalid CreateMove function signature")),
        }
    }

    pub fn call_paint_traverse(
        &self,
        this: *mut c_void,
        panel: *mut c_void,
        force_repaint: i8,
        allow_force: i8,
    ) -> Result<i64> {
        match self {
            FnSig::PaintTraverse(f) => Ok(f(this, panel, force_repaint, allow_force)),
            _ => Err(anyhow!("Invalid PaintTraverse function signature")),
        }
    }

    pub fn call_override_view(&self, this: *mut c_void, setup: *mut ViewSetup) -> Result<()> {
        match self {
            FnSig::OverrideView(f) => {
                f(this, setup);
                Ok(())
            }
            _ => Err(anyhow!("Invalid OverrideView function signature")),
        }
    }

    pub fn call_do_post_screen_space_effects(
        &self,
        this: *mut c_void,
        setup: *const ViewSetup,
    ) -> Result<bool> {
        match self {
            FnSig::DoPostScreenSpaceEffects(f) => Ok(f(this, setup)),
            _ => Err(anyhow!(
                "Invalid DoPostScreenSpaceEffects function signature"
            )),
        }
    }

    pub fn call_draw_model_execute(
        &self,
        this: *mut c_void,
        state: *mut c_void,
        info: *const ModelRenderInfo,
        bone_to_world: *mut Matrix3x4,
    ) -> Result<()> {
        match self {
            FnSig::DrawModelExecute(f) => {
                f(this, state, info, bone_to_world);
                Ok(())
            }
            _ => Err(anyhow!("Invalid DrawModelExecute function signature")),
        }
    }

    pub fn call_frame_stage_notify(&self, this: *mut c_void, stage: i32) -> Result<()> {
        match self {
            FnSig::FrameStageNotify(f) => {
                f(this, stage);
                Ok(())
            }
            _ => Err(anyhow!("Invalid FrameStageNotify function signature")),
        }
    }

    pub fn call_dispatch_user_message(
        &self,
        this: *mut c_void,
        msg_type: i32,
        message: *mut BfRead,
    ) -> Result<bool> {
        match self {
            FnSig::DispatchUserMessage(f) => Ok(f(this, msg_type, message)),
            _ => Err(anyhow!("Invalid DispatchUserMessage function signature")),
        }
    }

    pub fn call_send_datagram(&self, this: *mut c_void, datagram: *mut c_void) -> Result<i32> {
        match self {
            FnSig::SendDatagram(f) => Ok(f(this, datagram)),
            _ => Err(anyhow!("Invalid SendDatagram function signature")),
        }
    }

    pub fn call_input_create_move(
        &self,
        this: *mut c_void,
        sequence_number: i32,
        sample_time: f32,
        active: bool,
    ) -> Result<()> {
        match self {
            FnSig::InputCreateMove(f) => {
                f(this, sequence_number, sample_time, active);
                Ok(())
            }
            _ => Err(anyhow!("Invalid CInput::CreateMove function signature")),
        }
    }

    pub fn call_get_user_cmd(
        &self,
        this: *mut c_void,
        sequence_number: i32,
    ) -> Result<*mut UserCmd> {
        match self {
            FnSig::GetUserCmd(f) => Ok(f(this, sequence_number)),
            _ => Err(anyhow!("Invalid GetUserCmd function signature")),
        }
    }

    pub fn call_run_command(
        &self,
        this: *mut c_void,
        player: *mut c_void,
        cmd: *mut UserCmd,
        move_helper: *mut c_void,
    ) -> Result<()> {
        match self {
            FnSig::RunCommand(f) => {
                f(this, player, cmd, move_helper);
                Ok(())
            }
            _ => Err(anyhow!("Invalid RunCommand function signature")),
        }
    }

    pub fn call_poll_event(&self, a: *mut c_void) -> Result<i32> {
        match self {
            FnSig::PollEvent(f) => Ok(f(a)),
            _ => Err(anyhow!("Invalid PollEvent function signature")),
        }
    }

    pub fn call_swap_window(&self, window: *mut c_void) -> Result<i32> {
        match self {
            FnSig::SwapWindow(f) => Ok(f(window)),
            _ => Err(anyhow!("Invalid SwapWindow function signature")),
        }
    }

    pub fn from_ptr(ptr: *mut c_void, signature: Self) -> Self {
        match signature {
            FnSig::CreateMove(_) => FnSig::CreateMove(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, f32, *mut UserCmd) -> i64>(
                    ptr,
                )
            }),
            FnSig::PaintTraverse(_) => FnSig::PaintTraverse(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, *mut c_void, i8, i8) -> i64>(
                    ptr,
                )
            }),
            FnSig::OverrideView(_) => FnSig::OverrideView(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, *mut ViewSetup)>(ptr)
            }),
            FnSig::DoPostScreenSpaceEffects(_) => FnSig::DoPostScreenSpaceEffects(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, *const ViewSetup) -> bool>(
                    ptr,
                )
            }),
            FnSig::DrawModelExecute(_) => FnSig::DrawModelExecute(unsafe {
                mem::transmute::<
                    *mut c_void,
                    extern "C" fn(*mut c_void, *mut c_void, *const ModelRenderInfo, *mut Matrix3x4),
                >(ptr)
            }),
            FnSig::FrameStageNotify(_) => FnSig::FrameStageNotify(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, i32)>(ptr)
            }),
            FnSig::DispatchUserMessage(_) => FnSig::DispatchUserMessage(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, i32, *mut BfRead) -> bool>(
                    ptr,
                )
            }),
            FnSig::SendDatagram(_) => FnSig::SendDatagram(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, *mut c_void) -> i32>(ptr)
            }),
            FnSig::InputCreateMove(_) => FnSig::InputCreateMove(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, i32, f32, bool)>(ptr)
            }),
            FnSig::GetUserCmd(_) => FnSig::GetUserCmd(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, i32) -> *mut UserCmd>(ptr)
            }),
            FnSig::RunCommand(_) => FnSig::RunCommand(unsafe {
                mem::transmute::<
                    *mut c_void,
                    extern "C" fn(*mut c_void, *mut c_void, *mut UserCmd, *mut c_void),
                >(ptr)
            }),
            FnSig::PollEvent(_) => FnSig::PollEvent(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void) -> i32>(ptr)
            }),
            FnSig::SwapWindow(_) => FnSig::SwapWindow(unsafe {
                mem::transmute::<*mut c_void, extern "C" fn(*mut c_void) -> i32>(ptr)
            }),
            FnSig::None => FnSig::None,
        }
    }

    pub fn as_ptr(&self) -> Result<*mut c_void> {
        match self {
            FnSig::CreateMove(f) => Ok(*f as *mut c_void),
            FnSig::PaintTraverse(f) => Ok(*f as *mut c_void),
            FnSig::OverrideView(f) => Ok(*f as *mut c_void),
            FnSig::DoPostScreenSpaceEffects(f) => Ok(*f as *mut c_void),
            FnSig::DrawModelExecute(f) => Ok(*f as *mut c_void),
            FnSig::FrameStageNotify(f) => Ok(*f as *mut c_void),
            FnSig::DispatchUserMessage(f) => Ok(*f as *mut c_void),
            FnSig::SendDatagram(f) => Ok(*f as *mut c_void),
            FnSig::InputCreateMove(f) => Ok(*f as *mut c_void),
            FnSig::GetUserCmd(f) => Ok(*f as *mut c_void),
            FnSig::RunCommand(f) => Ok(*f as *mut c_void),
            FnSig::PollEvent(f) => Ok(*f as *mut c_void),
            FnSig::SwapWindow(f) => Ok(*f as *mut c_void),
            FnSig::None => Err(anyhow!("FnSig is None")),
        }
    }
}
