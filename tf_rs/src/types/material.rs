use std::ffi::{CStr, c_char, c_void};

use crate::{traits::FromRaw, vfunc};

pub const MATERIAL_VAR_NO_DRAW: i32 = 1 << 2;
pub const MATERIAL_VAR_IGNORE_Z: i32 = 1 << 15;

#[derive(Copy, Clone)]
pub struct Material {
    pub this: *mut c_void,
    pub vtable: *mut *mut c_void,
}

unsafe impl Send for Material {}
unsafe impl Sync for Material {}

impl FromRaw for Material {
    fn from_raw(raw: *mut c_void) -> Self {
        let vtable = unsafe { *(raw as *mut *mut *mut c_void) };
        Material { this: raw, vtable }
    }
}

impl Material {
    /// Load the material's shader and parameters now, rather than on first use
    pub fn precache(&self) {
        let f = vfunc!(self.vtable, 4, (*mut c_void) -> i32);
        f(self.this);
    }

    /// The material's shader parameters, none until it's precached
    pub fn shader_params(&self) -> &[*mut c_void] {
        let count = vfunc!(self.vtable, 40, (*mut c_void) -> i32)(self.this);
        let params = vfunc!(self.vtable, 41, (*mut c_void) -> *const *mut c_void)(self.this);
        if params.is_null() || count <= 0 {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(params, count as usize) }
    }

    /// Keep the material loaded. A map change unloads every material nothing holds a reference
    /// to, dropping its parameters and the flags set on it
    pub fn increment_reference_count(&self) {
        let f = vfunc!(self.vtable, 12, (*mut c_void) -> ());
        f(self.this);
    }

    pub fn set_material_var_flags(&self, flag: i32, on: bool) {
        let f = vfunc!(self.vtable, 29, (*mut c_void, i32, bool) -> ());
        f(self.this, flag, on);
    }
}

/// A shader parameter of a material
#[derive(Copy, Clone)]
pub struct MaterialVar {
    this: *mut c_void,
    vtable: *mut *mut c_void,
}

unsafe impl Send for MaterialVar {}
unsafe impl Sync for MaterialVar {}

impl FromRaw for MaterialVar {
    fn from_raw(raw: *mut c_void) -> Self {
        let vtable = unsafe { *(raw as *mut *mut *mut c_void) };
        MaterialVar { this: raw, vtable }
    }
}

impl MaterialVar {
    pub fn name(&self) -> &CStr {
        let f = vfunc!(self.vtable, 1, (*mut c_void) -> *const c_char);
        unsafe { CStr::from_ptr(f(self.this)) }
    }

    /// The name's symbol, which identifies it without a lookup in the symbol table
    pub fn name_symbol(&self) -> u16 {
        let f = vfunc!(self.vtable, 2, (*mut c_void) -> u16);
        f(self.this)
    }

    pub fn set_float(&self, value: f32) {
        let f = vfunc!(self.vtable, 3, (*mut c_void, f32) -> ());
        f(self.this, value);
    }

    pub fn set_vec3(&self, x: f32, y: f32, z: f32) {
        let f = vfunc!(self.vtable, 11, (*mut c_void, f32, f32, f32) -> ());
        f(self.this, x, y, z);
    }
}
