//! What the browser needs for the game to start quickly: without this, boarding froze the page for
//! more than a minute on a first visit.

use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;
use bevy::shader::Source;

use crate::sky::MainCamera;

/// Memory asked for at once, about what the game comes to use. Growing the module's memory is slow
/// in a browser, and the allocator does it by the smallest steps: 19 seconds of them while the
/// station is built. Nothing is taken from the machine until it is written to.
const MEMORY: usize = 700 << 20;
/// On a phone, whose browser closes the page that asks for too much.
const MEMORY_PHONE: usize = 300 << 20;

/// The module's own start, once. Where nothing calls it, the linker has every call from the page to
/// the game run it again (thousands a second, with the sound and the socket), each time registering
/// every type of Bevy anew: a third of each frame, and more as time went by.
#[cfg(target_arch = "wasm32")]
pub fn start_once() {
    unsafe extern "C" {
        fn __wasm_call_ctors();
    }
    // SAFETY: made by the linker, without arguments; called here only, first thing.
    unsafe {
        __wasm_call_ctors();
    }
}

pub fn reserve_memory() {
    let much = if crate::touch::a_phone() {
        MEMORY_PHONE
    } else {
        MEMORY
    };
    let mut block = Vec::<u8>::new();
    // (Refused, the game grows its memory as it goes.)
    if block.try_reserve_exact(much).is_ok() {
        std::hint::black_box(block.as_mut_ptr());
    }
}

pub struct WebPlugin;

impl Plugin for WebPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, ask_for_shadows)
            .add_systems(Update, (lighten_shadows, simple_filter));
    }
}

/// Bevy's shader library of shadows, until it is lightened.
#[derive(Resource)]
struct Shadows(Handle<Shader>);

fn ask_for_shadows(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Shadows(
        assets.load("embedded://bevy_pbr/render/shadows.wgsl"),
    ));
}

/// A browser on Windows compiles each material's shader in ten seconds, eight of them for shadows
/// the game never has: those of lamps, and soft ones. They are taken out, before any material is
/// drawn.
fn lighten_shadows(
    mut commands: Commands,
    shadows: Option<Res<Shadows>>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    let Some(shadows) = shadows else {
        return;
    };
    let Some(shader) = shaders.get(&shadows.0) else {
        return;
    };
    commands.remove_resource::<Shadows>();
    let light = match &shader.source {
        Source::Wgsl(source) => lighter(source),
        _ => None,
    };
    let Some(light) = light else {
        warn!("Bevy's shadows are no longer written as expected: the shaders stay slow to compile");
        return;
    };
    let light = Shader::from_wgsl(light, shader.path.clone());
    shaders.insert(&shadows.0, light).ok();
}

fn lighter(source: &str) -> Option<String> {
    let mut light = source.replace("\r\n", "\n");
    for name in ["fn fetch_point_shadow(", "fn fetch_spot_shadow("] {
        let body = light.find(name)?;
        let body = body + light[body..].find("{\n")? + 2;
        let end = body + light[body..].find("\n}\n")?;
        light.replace_range(body..end, "    return 1.0;");
    }
    let soft = light.find("    if ((*light).soft_shadow_size > 0.0) {\n")?;
    let end = soft + light[soft..].find("\n    }\n")? + "\n    }\n".len();
    light.replace_range(soft..end, "");
    Some(light)
}

/// One look at the shadow map rather than nine: the rest of the shadows' share.
fn simple_filter(mut commands: Commands, cameras: Query<Entity, Added<MainCamera>>) {
    for camera in &cameras {
        commands
            .entity(camera)
            .insert(ShadowFilteringMethod::Hardware2x2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_shadows_never_used_are_taken_out() {
        let source = "fn fetch_point_shadow(\n    a: u32,\n) -> f32 {\n    if (a > 0u) {\n        \
                      return pcss();\n    }\n    return point();\n}\n\nfn fetch_spot_shadow(a: u32) \
                      -> f32 {\n    return spot();\n}\n\nfn sample_directional_cascade() -> f32 {\n\
                      \x20   if ((*light).soft_shadow_size > 0.0) {\n        return pcss(\n        \
                      );\n    }\n\n    return sun();\n}\n";
        let light = lighter(source).expect("it is written so");
        assert!(!light.contains("pcss") && !light.contains("point()") && !light.contains("spot()"));
        assert!(light.contains("return sun();") && light.matches("return 1.0;").count() == 2);
        assert!(lighter("fn other() {}").is_none());
    }
}
