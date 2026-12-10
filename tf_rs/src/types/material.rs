use std::{
    ffi::{CStr, c_char, c_void},
    sync::atomic::AtomicU32,
};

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
    /// The material's shader parameter `name`, if its shader has one
    pub fn find_var(&self, name: &CStr) -> Option<MaterialVar> {
        let f =
            vfunc!(self.vtable, 11, (*mut c_void, *const c_char, *mut bool, bool) -> *mut c_void);
        let mut found = false;
        let ptr = f(self.this, name.as_ptr(), &mut found, false);
        (found && !ptr.is_null()).then(|| MaterialVar::from_raw(ptr))
    }

    /// The material's shader parameter `name`, looked up through `cache` so that after the
    /// first call the symbol table isn't touched. The table's lookups aren't safe alongside the
    /// render thread's: one running on each thread can hand either of them the other's symbol
    pub fn find_var_fast(&self, name: &CStr, cache: &AtomicU32) -> Option<MaterialVar> {
        let f = vfunc!(self.vtable, 47, (*mut c_void, *const c_char, *mut u32) -> *mut c_void);
        let ptr = f(self.this, name.as_ptr(), cache.as_ptr());
        (!ptr.is_null()).then(|| MaterialVar::from_raw(ptr))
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
    pub fn set_float(&self, value: f32) {
        let f = vfunc!(self.vtable, 3, (*mut c_void, f32) -> ());
        f(self.this, value);
    }

    pub fn set_vec3(&self, x: f32, y: f32, z: f32) {
        let f = vfunc!(self.vtable, 11, (*mut c_void, f32, f32, f32) -> ());
        f(self.this, x, y, z);
    }
}
