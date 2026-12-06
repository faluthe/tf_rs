//! The game's rigid body physics (vphysics.so), used to fly physics projectiles the way the
//! server does. Vtable slots are for the Linux build, where virtual destructors take two.

use std::ffi::{c_char, c_void};

use crate::{types::Vec3, vfunc};

fn vtable(this: *mut c_void) -> *mut *mut c_void {
    unsafe { *(this as *mut *mut *mut c_void) }
}

/// IPhysics
#[derive(Default, Clone)]
pub struct Physics {
    this: *mut c_void,
}

impl Physics {
    pub fn new(this: *mut c_void) -> Self {
        Physics { this }
    }

    pub fn is_valid(&self) -> bool {
        !self.this.is_null()
    }

    pub fn create_environment(&self) -> Option<PhysicsEnvironment> {
        let f = vfunc!(vtable(self.this), 5, (*mut c_void) -> *mut c_void);
        let env = f(self.this);
        (!env.is_null()).then_some(PhysicsEnvironment { this: env })
    }
}

/// IPhysicsCollision
#[derive(Default, Clone)]
pub struct PhysicsCollision {
    this: *mut c_void,
}

impl PhysicsCollision {
    pub fn new(this: *mut c_void) -> Self {
        PhysicsCollision { this }
    }

    pub fn is_valid(&self) -> bool {
        !self.this.is_null()
    }

    /// A box shaped collision model, for objects
    pub fn bbox_to_collide(&self, mins: &Vec3, maxs: &Vec3) -> *mut c_void {
        let f = vfunc!(
            vtable(self.this),
            30,
            (*mut c_void, *const Vec3, *const Vec3) -> *mut c_void
        );
        f(self.this, mins, maxs)
    }
}

/// objectparams_t
#[repr(C)]
pub struct ObjectParams {
    pub mass_center_override: *mut Vec3,
    pub mass: f32,
    pub inertia: f32,
    pub damping: f32,
    pub rot_damping: f32,
    pub rot_inertia_limit: f32,
    pub name: *const c_char,
    pub game_data: *mut c_void,
    pub volume: f32,
    pub drag_coefficient: f32,
    pub enable_collisions: bool,
}

/// physics_performanceparams_t
#[repr(C)]
pub struct PerformanceParams {
    pub max_collisions_per_object_per_timestep: i32,
    pub max_collision_checks_per_timestep: i32,
    pub max_velocity: f32,
    pub max_angular_velocity: f32,
    pub look_ahead_time_objects_vs_world: f32,
    pub look_ahead_time_objects_vs_object: f32,
    pub min_friction_mass: f32,
    pub max_friction_mass: f32,
}

impl Default for PerformanceParams {
    /// physics_performanceparams_t::Defaults
    fn default() -> Self {
        PerformanceParams {
            max_collisions_per_object_per_timestep: 6,
            max_collision_checks_per_timestep: 250,
            max_velocity: 2000.0,
            max_angular_velocity: 360.0 * 10.0,
            look_ahead_time_objects_vs_world: 1.0,
            look_ahead_time_objects_vs_object: 0.5,
            min_friction_mass: 10.0,
            max_friction_mass: 2500.0,
        }
    }
}

/// IPhysicsEnvironment
#[derive(Clone, Copy)]
pub struct PhysicsEnvironment {
    this: *mut c_void,
}

unsafe impl Send for PhysicsEnvironment {}

impl PhysicsEnvironment {
    pub fn set_gravity(&self, gravity: &Vec3) {
        let f = vfunc!(vtable(self.this), 4, (*mut c_void, *const Vec3) -> ());
        f(self.this, gravity)
    }

    pub fn set_air_density(&self, density: f32) {
        let f = vfunc!(vtable(self.this), 6, (*mut c_void, f32) -> ());
        f(self.this, density)
    }

    pub fn create_poly_object(
        &self,
        collide: *const c_void,
        material: i32,
        position: &Vec3,
        angles: &Vec3,
        params: &mut ObjectParams,
    ) -> Option<PhysicsObject> {
        let f = vfunc!(
            vtable(self.this),
            8,
            (*mut c_void, *const c_void, i32, *const Vec3, *const Vec3, *mut ObjectParams) -> *mut c_void
        );
        let object = f(self.this, collide, material, position, angles, params);
        (!object.is_null()).then_some(PhysicsObject { this: object })
    }

    pub fn simulate(&self, dt: f32) {
        let f = vfunc!(vtable(self.this), 35, (*mut c_void, f32) -> ());
        f(self.this, dt)
    }

    pub fn reset_simulation_clock(&self) {
        let f = vfunc!(vtable(self.this), 40, (*mut c_void) -> ());
        f(self.this)
    }

    pub fn set_performance_settings(&self, params: &PerformanceParams) {
        let f = vfunc!(
            vtable(self.this),
            60,
            (*mut c_void, *const PerformanceParams) -> ()
        );
        f(self.this, params)
    }
}

/// IPhysicsObject, a CPhysicsObject
#[derive(Clone, Copy)]
pub struct PhysicsObject {
    this: *mut c_void,
}

unsafe impl Send for PhysicsObject {}

/// CPhysicsObject::m_pCollide, m_dragBasis and m_angDragBasis
const COLLIDE: usize = 0x18;
const DRAG_BASIS: usize = 0x28;
const ANG_DRAG_BASIS: usize = 0x34;

impl PhysicsObject {
    pub fn wake(&self) {
        let f = vfunc!(vtable(self.this), 25, (*mut c_void) -> ());
        f(self.this)
    }

    pub fn set_drag_coefficient(&self, drag: f32, angular: f32) {
        let (mut drag, mut angular) = (drag, angular);
        let f = vfunc!(vtable(self.this), 37, (*mut c_void, *mut f32, *mut f32) -> ());
        f(self.this, &mut drag, &mut angular)
    }

    pub fn set_position(&self, position: &Vec3, angles: &Vec3, teleport: bool) {
        let f = vfunc!(
            vtable(self.this),
            46,
            (*mut c_void, *const Vec3, *const Vec3, bool) -> ()
        );
        f(self.this, position, angles, teleport)
    }

    /// Position and angles
    pub fn position(&self) -> (Vec3, Vec3) {
        let (mut position, mut angles) = (Vec3::default(), Vec3::default());
        let f = vfunc!(vtable(self.this), 48, (*mut c_void, *mut Vec3, *mut Vec3) -> ());
        f(self.this, &mut position, &mut angles);
        (position, angles)
    }

    pub fn set_velocity(&self, velocity: &Vec3, angular: &Vec3) {
        let f = vfunc!(
            vtable(self.this),
            50,
            (*mut c_void, *const Vec3, *const Vec3) -> ()
        );
        f(self.this, velocity, angular)
    }

    pub fn collide(&self) -> *const c_void {
        let f = vfunc!(vtable(self.this), 74, (*mut c_void) -> *const c_void);
        f(self.this)
    }

    /// Whether the fields written directly are where they're expected, by checking one that
    /// can also be read through the vtable
    pub fn layout_matches(&self) -> bool {
        let field = unsafe { *((self.this as usize + COLLIDE) as *const *const c_void) };
        !field.is_null() && field == self.collide()
    }

    /// Drag against moving and turning along each of the object's axes, the server's comes from
    /// the projectile model's shape
    pub fn set_drag_basis(&self, linear: &Vec3, angular: &Vec3) {
        unsafe {
            *((self.this as usize + DRAG_BASIS) as *mut Vec3) = *linear;
            *((self.this as usize + ANG_DRAG_BASIS) as *mut Vec3) = *angular;
        }
    }
}
