//! Reuse the last presented Glow frame during passive pointer motion.
//! Bear PDF and Bear Torrent patch for eframe 0.38.1.

use crate::egui::epaint::textures::TexturesDelta;
use crate::egui::epaint::{Primitive, Vertex};
use crate::egui::{ClippedPrimitive, Event, TextureId};

// Retain at most one modest set of meshes. A very large selection or page
// overlay should not raise the application's steady-state memory use.
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Surface {
    pub size: [u32; 2],
    pub pixels_per_point: f32,
    pub clear_color: [f32; 4],
}

type Scene = Vec<ClippedPrimitive>;

#[derive(Default)]
pub(super) struct History {
    presented: Option<(Surface, Scene)>,
    follow_ups: u8,
}

impl History {
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    // Check queued input without consuming it or advancing the pass count.
    pub fn can_defer(&self, events: &[Event], button_down: bool) -> bool {
        self.presented.is_some()
            && !button_down
            && (!events.is_empty() || self.follow_ups > 0)
            && events.iter().all(is_motion)
    }

    // egui 0.38 schedules two settling passes for a pointer event. Run
    // both so timers, workers, cursor changes and hit testing still work.
    // Only the redundant physical redraws are candidates for removal.
    pub fn passive(&mut self, events: &[Event], button_down: bool) -> bool {
        if button_down || !events.iter().all(is_motion) {
            self.follow_ups = 0;
            return false;
        }
        if !events.is_empty() {
            self.follow_ups = 2;
        } else if self.follow_ups != 0 {
            self.follow_ups -= 1;
        } else {
            return false;
        }
        true
    }

    pub fn unchanged(
        &self,
        surface: Surface,
        primitives: &[ClippedPrimitive],
        textures: &TexturesDelta,
    ) -> bool {
        let Some((last, previous)) = &self.presented else {
            return false;
        };
        textures.is_empty()
            && *last == surface
            && previous.len() == primitives.len()
            && previous.iter().zip(primitives).all(same_primitive)
    }

    // Take ownership only after a successful swap. Never trust a raw GL
    // texture or a paint callback, which can change behind egui's back.
    pub fn presented(&mut self, surface: Surface, scene: Scene) {
        let fits = cacheable(&scene, scene.capacity());
        self.presented = fits.then_some((surface, scene));
    }
}

fn is_motion(event: &Event) -> bool {
    matches!(event, Event::PointerMoved(_) | Event::MouseMoved(_))
}

fn cacheable(primitives: &[ClippedPrimitive], capacity: usize) -> bool {
    let mut bytes = capacity * size_of::<ClippedPrimitive>();
    if bytes > MAX_BYTES {
        return false;
    }
    for item in primitives {
        match &item.primitive {
            Primitive::Clear(_) => {}
            Primitive::Callback(_) => return false,
            Primitive::Mesh(mesh) => {
                if matches!(mesh.texture_id, TextureId::User(_)) {
                    return false;
                }
                bytes += mesh.indices.capacity() * size_of::<u32>()
                    + mesh.vertices.capacity() * size_of::<Vertex>();
                if bytes > MAX_BYTES {
                    return false;
                }
            }
        }
    }
    true
}

fn same_primitive((a, b): (&ClippedPrimitive, &ClippedPrimitive)) -> bool {
    a.clip_rect == b.clip_rect
        && match (&a.primitive, &b.primitive) {
            (Primitive::Mesh(left), Primitive::Mesh(right)) => left == right,
            (Primitive::Clear(left), Primitive::Clear(right)) => left == right,
            _ => false,
        }
}
