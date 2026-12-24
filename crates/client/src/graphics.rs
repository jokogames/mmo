//! The graphics settings: one table of everything that can be changed, its choices and what the
//! presets give it, and what each does. A setting is the number of its choice; the panel that shows
//! them is in `settings.rs`, and they are kept by `memory.rs`.

use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::fxaa::{Fxaa, Sensitivity};
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap,
    ShadowFilteringMethod,
};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::{
    MonitorSelection, PresentMode, PrimaryWindow, VideoModeSelection, WindowMode, WindowResized,
};

use crate::player::{Footing, Player};
use crate::ship::Helm;
use crate::sky::MainCamera;

/// The pages of the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Play,
    Screen,
    Image,
    Light,
    World,
}

pub const TABS: [(Tab, &str, &str); 5] = [
    (Tab::Play, "Game", "Jeu"),
    (Tab::Screen, "Display", "Affichage"),
    (Tab::Image, "Image", "Image"),
    (Tab::Light, "Light", "Lumière"),
    (Tab::World, "World", "Monde"),
];

/// Two languages: English, French.
type Words = (&'static str, &'static str);

/// A setting as it is shown: its choices, the one it has at first, and the one each of the four
/// presets gives it (none for a matter of taste).
pub struct Spec {
    pub param: Param,
    pub tab: Tab,
    pub name: Words,
    pub hint: Words,
    pub choices: &'static [Words],
    normal: u8,
    presets: Option<[u8; 4]>,
    /// Whether it means something in a browser.
    web: bool,
}

macro_rules! settings {
    ($($param:ident $tab:ident $web:literal $normal:literal $presets:expr, $name:expr, $hint:expr, $choices:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Param { $($param),* }

        pub const SPECS: &[Spec] = &[$(Spec {
            param: Param::$param,
            tab: Tab::$tab,
            name: $name,
            hint: $hint,
            choices: &$choices,
            normal: $normal,
            presets: $presets,
            web: $web,
        }),*];
    };
}

const PERCENTS: [Words; 11] = [
    ("50 %", "50 %"),
    ("60 %", "60 %"),
    ("70 %", "70 %"),
    ("80 %", "80 %"),
    ("90 %", "90 %"),
    ("Normal", "Normal"),
    ("110 %", "110 %"),
    ("120 %", "120 %"),
    ("130 %", "130 %"),
    ("140 %", "140 %"),
    ("150 %", "150 %"),
];
const STRENGTHS: [Words; 5] = [
    ("Off", "Aucun"),
    ("Light", "Léger"),
    ("Medium", "Moyen"),
    ("Strong", "Fort"),
    ("Full", "Maximal"),
];

const LOUDNESS: [Words; 6] = [
    ("Off", "Coupé"),
    ("25 %", "25 %"),
    ("50 %", "50 %"),
    ("75 %", "75 %"),
    ("100 %", "100 %"),
    ("150 %", "150 %"),
];

settings! {
    View Play true 0 None, ("View", "Vue"),
        ("Also with V, or the wheel.", "Aussi avec V, ou la molette."),
        [("First person", "Première personne"), ("Third person", "Troisième personne")];
    Fov Play true 3 None, ("Field of view", "Champ de vision"),
        ("How wide one sees, from top to bottom.", "L'ouverture de la vue, de haut en bas."),
        [("45°", "45°"), ("50°", "50°"), ("55°", "55°"), ("60°", "60°"), ("65°", "65°"),
         ("70°", "70°"), ("75°", "75°"), ("80°", "80°"), ("90°", "90°")];
    HeadBob Play true 1 None, ("Head movements", "Mouvements de tête"),
        ("The view sways a little as one walks, in first person.", "La vue balance un peu en marchant, à la première personne."),
        [("Off", "Aucun"), ("Light", "Légers"), ("Full", "Marqués")];
    Sensitivity Play true 3 None, ("Mouse sensitivity", "Sensibilité de la souris"),
        ("On foot, in flight and in build mode.", "À pied, en vol et en construction."),
        [("40 %", "40 %"), ("60 %", "60 %"), ("80 %", "80 %"), ("100 %", "100 %"), ("125 %", "125 %"),
         ("150 %", "150 %"), ("200 %", "200 %"), ("300 %", "300 %")];
    InvertY Play true 0 None, ("Invert the vertical axis", "Inverser l'axe vertical"),
        ("Mouse forward: look down.", "Souris vers l'avant : regarder en bas."),
        [("No", "Non"), ("Yes", "Oui")];
    MusicVolume Play true 4 None, ("Music", "Musique"),
        ("M turns it off and on too.", "M la coupe et la remet aussi."), LOUDNESS;
    SoundVolume Play true 4 None, ("Sounds", "Sons"),
        ("Engines, steps, the station, the interface.", "Moteurs, pas, station, interface."), LOUDNESS;
    Ui Play true 4 None, ("Interface size", "Taille de l'interface"),
        ("Texts, buttons and panels.", "Les textes, les boutons et les panneaux."),
        [("60 %", "60 %"), ("70 %", "70 %"), ("80 %", "80 %"), ("90 %", "90 %"), ("100 %", "100 %"),
         ("110 %", "110 %"), ("120 %", "120 %")];
    Rate Play true 0 None, ("Frames a second, shown", "Compteur d'images par seconde"),
        ("Also with F3.", "Aussi avec F3."),
        [("Hidden", "Masqué"), ("Shown", "Affiché")];
    Names Play true 2 None, ("Players' names", "Noms des joueurs"),
        ("How far they are read over heads.", "Jusqu'où ils se lisent au-dessus des têtes."),
        [("Hidden", "Masqués"), ("20 m", "20 m"), ("40 m", "40 m"), ("80 m", "80 m"), ("150 m", "150 m")];
    Bodies Play true 3 None, ("Names in space", "Noms dans l'espace"),
        ("Worlds, stars, stations and bases.", "Mondes, étoiles, stations et bases."),
        [("Hidden", "Masqués"), ("5 at most", "5 au plus"), ("15 at most", "15 au plus"), ("All", "Tous")];

    Window Screen false 0 None, ("Window mode", "Mode d'affichage"),
        ("How the game takes the screen.", "La façon dont le jeu occupe l'écran."),
        [("Window", "Fenêtré"), ("Borderless", "Plein écran fenêtré"), ("Full screen", "Plein écran")];
    Size Screen false 0 None, ("Window size", "Taille de la fenêtre"),
        ("In a window only.", "En mode fenêtré seulement."),
        [("As it is", "Libre"), ("1280 × 720", "1280 × 720"), ("1600 × 900", "1600 × 900"),
         ("1920 × 1080", "1920 × 1080"), ("2560 × 1440", "2560 × 1440")];
    Scale Screen true 5 Some([2, 4, 5, 5]), ("Render scale", "Échelle de rendu"),
        ("The size the view is drawn at: lower spares the graphics card most.",
         "La taille à laquelle la vue est dessinée : la baisser est ce qui soulage le plus la carte graphique."),
        [("50 %", "50 %"), ("60 %", "60 %"), ("70 %", "70 %"), ("80 %", "80 %"), ("90 %", "90 %"),
         ("100 %", "100 %"), ("125 %", "125 %"), ("150 %", "150 %")];
    Filter Screen true 0 None, ("Scaling", "Mise à l'échelle"),
        ("How the view is stretched when its scale is not 100 %.",
         "Comment la vue est étirée quand son échelle n'est pas de 100 %."),
        [("Smooth", "Lissée"), ("Crisp pixels", "Pixels nets")];
    Vsync Screen false 1 None, ("Vertical sync", "Synchronisation verticale"),
        ("On: no torn image. Off: the shortest delay.", "Activée : pas d'image déchirée. Désactivée : le moins de délai."),
        [("Off", "Désactivée"), ("On", "Activée")];
    Latency Screen false 1 None, ("Frames ahead", "Images d'avance"),
        ("Fewer answer the mouse sooner, more are steadier.", "Moins : la souris répond plus vite. Plus : c'est plus régulier."),
        [("1", "1"), ("2", "2"), ("3", "3")];
    Limit Screen false 0 None, ("Most frames a second", "Images par seconde au plus"),
        ("Spares the machine, and its noise.", "Ménage la machine, et son bruit."),
        [("No limit", "Sans limite"), ("30", "30"), ("60", "60"), ("75", "75"), ("90", "90"),
         ("120", "120"), ("144", "144"), ("165", "165"), ("240", "240")];
    Idle Screen false 1 None, ("In the background", "En arrière-plan"),
        ("Frames a second while another window has the focus.", "Images par seconde quand une autre fenêtre est devant."),
        [("No limit", "Sans limite"), ("60", "60"), ("30", "30"), ("10", "10")];

    Smoothing Image true 0 Some([0, 1, 1, 3]), ("Antialiasing", "Anticrénelage"),
        ("Smooths the steps along edges. FXAA costs little; MSAA is cleaner and costs more.",
         "Lisse les marches des contours. FXAA coûte peu ; MSAA est plus net et coûte plus."),
        [("Off", "Aucun"), ("FXAA", "FXAA"), ("MSAA ×4", "MSAA ×4"), ("MSAA ×4 + FXAA", "MSAA ×4 + FXAA")];
    Edges Image true 2 Some([1, 1, 2, 3]), ("FXAA quality", "Qualité du FXAA"),
        ("How faint an edge is still smoothed.", "Jusqu'à quels contours le lissage agit."),
        [("Low", "Basse"), ("Medium", "Moyenne"), ("High", "Haute"), ("Ultra", "Ultra")];
    Sharpness Image true 0 None, ("Sharpening", "Netteté"),
        ("Brings details out, above all at a low render scale.", "Fait ressortir les détails, surtout à basse échelle de rendu."),
        STRENGTHS;
    Brightness Image true 5 None, ("Brightness", "Luminosité"),
        ("Of the whole image.", "De toute l'image."), PERCENTS;
    Contrast Image true 5 None, ("Contrast", "Contraste"),
        ("Between the dark and the light.", "Entre le sombre et le clair."), PERCENTS;
    Gamma Image true 5 None, ("Gamma", "Gamma"),
        ("Opens or closes the shadows, leaving black and white where they are.",
         "Ouvre ou ferme les ombres, sans toucher au noir ni au blanc."), PERCENTS;
    Saturation Image true 5 None, ("Saturation", "Saturation"),
        ("How vivid colours are.", "La vivacité des couleurs."), PERCENTS;
    Warmth Image true 2 None, ("Colour temperature", "Température des couleurs"),
        ("From blue to amber.", "Du bleu à l'ambre."),
        [("Cold", "Froide"), ("Cool", "Fraîche"), ("Neutral", "Neutre"), ("Warm", "Chaude"), ("Very warm", "Très chaude")];
    Vignette Image true 0 None, ("Vignette", "Vignettage"),
        ("Darkens the corners.", "Assombrit les coins."), STRENGTHS;
    Fringe Image true 0 None, ("Chromatic aberration", "Aberration chromatique"),
        ("Coloured fringes near the edges, as through a lens.", "Des franges colorées vers les bords, comme à travers une lentille."),
        STRENGTHS;
    Grain Image true 0 None, ("Film grain", "Grain de film"),
        ("A fine noise over the image.", "Un bruit fin sur l'image."), STRENGTHS;
    Sight Image true 0 None, ("Colour vision", "Vision des couleurs"),
        ("Shifts the colours one tells apart badly.", "Décale les couleurs que l'on distingue mal."),
        [("Unchanged", "Inchangée"), ("Protanopia", "Protanopie"), ("Deuteranopia", "Deutéranopie"), ("Tritanopia", "Tritanopie")];

    Bloom Light true 2 Some([0, 1, 2, 2]), ("Glow", "Halo des lumières"),
        ("The light that spreads round neons and stars.", "La lumière qui déborde des néons et des étoiles."),
        [("Off", "Aucun"), ("Light", "Léger"), ("Normal", "Normal"), ("Strong", "Fort")];
    Glare Light true 2 None, ("Sun's glare", "Éclat du Soleil"),
        ("Its corona and its rays.", "Sa couronne et ses rayons."),
        [("Disc only", "Disque seul"), ("Light", "Léger"), ("Normal", "Normal"), ("Strong", "Fort")];
    Visor Light true 1 None, ("Sun visor and windows", "Visière et vitres solaires"),
        ("How dark they turn before the Sun. They always do.", "Leur assombrissement face au Soleil. Il y en a toujours un."),
        [("Light", "Léger"), ("Normal", "Normal"), ("Strong", "Fort")];
    Shadows Light true 1 Some([0, 1, 1, 1]), ("Sun's shadows", "Ombres du Soleil"),
        ("Without them, sunlight does not enter the station.", "Sans elles, la lumière du Soleil n'entre pas dans la station."),
        [("Off", "Désactivées"), ("On", "Activées")];
    ShadowMap Light true 1 Some([0, 1, 1, 3]), ("Shadow resolution", "Résolution des ombres"),
        ("How fine their outline is.", "La finesse de leur contour."),
        [("512", "512"), ("1024", "1024"), ("2048", "2048"), ("4096", "4096")];
    ShadowReach Light true 2 Some([0, 1, 2, 3]), ("Shadow distance", "Distance des ombres"),
        ("How far from the view they are drawn.", "Jusqu'où elles sont dessinées."),
        [("60 m", "60 m"), ("120 m", "120 m"), ("250 m", "250 m"), ("500 m", "500 m"), ("1 km", "1 km")];
    Cascades Light true 1 Some([0, 1, 1, 3]), ("Shadow cascades", "Cascades d'ombres"),
        ("More keep near shadows fine over a long distance.", "Plus il y en a, plus les ombres proches restent fines sur une longue distance."),
        [("1", "1"), ("2", "2"), ("3", "3"), ("4", "4")];
    ShadowFilter Light false 1 Some([0, 1, 1, 1]), ("Shadow softness", "Douceur des ombres"),
        ("The smoothing of their edges.", "Le lissage de leurs bords."),
        [("Sharp", "Nette"), ("Soft", "Douce")];
    Lamps Light true 4 Some([1, 3, 4, 4]), ("Lamps lit at once", "Lampes allumées à la fois"),
        ("The nearest of the station's.", "Les plus proches dans la station."),
        [("12", "12"), ("20", "20"), ("28", "28"), ("40", "40"), ("56", "56")];
    Ambient Light true 2 None, ("Ambient light", "Lumière ambiante"),
        ("What lights the places no lamp reaches.", "Ce qui éclaire les endroits qu'aucune lampe n'atteint."),
        [("Very low", "Très faible"), ("Low", "Faible"), ("Normal", "Normale"), ("High", "Forte"), ("Very high", "Très forte")];
    Sunlight Light true 2 None, ("Sunlight", "Lumière du Soleil"),
        ("How strongly it lights worlds and ships.", "La force avec laquelle il éclaire les mondes et les vaisseaux."),
        [("Very low", "Très faible"), ("Low", "Faible"), ("Normal", "Normale"), ("High", "Forte"), ("Very high", "Très forte")];

    Ground World true 2 Some([0, 1, 2, 4]), ("Ground detail", "Détail du sol"),
        ("How far from the view the blocks of worlds stay fine.", "Jusqu'où les blocs des mondes restent fins."),
        [("Low", "Bas"), ("Medium", "Moyen"), ("High", "Haut"), ("Very high", "Très haut"), ("Ultra", "Ultra")];
    GroundSpeed World true 1 Some([0, 1, 1, 2]), ("Ground generation", "Génération du sol"),
        ("How much of it is made at once: faster may stutter.", "Combien il s'en fabrique à la fois : plus vite peut saccader."),
        [("Gentle", "Douce"), ("Normal", "Normale"), ("Fast", "Rapide")];
    GroundShadows World true 2 Some([0, 1, 2, 3]), ("Relief's shadows", "Ombres du relief"),
        ("Which ground casts shadows; for the ground made from now on.", "Quel sol porte des ombres ; vaut pour le sol fabriqué à partir de maintenant."),
        [("None", "Aucune"), ("Near", "Proche"), ("Normal", "Normal"), ("Far", "Lointain")];
    Air World true 1 Some([1, 1, 1, 1]), ("Atmospheres", "Atmosphères"),
        ("The air of the worlds, seen from space and from the ground.", "L'air des mondes, vu de l'espace et du sol."),
        [("Off", "Masquées"), ("On", "Affichées")];
    Stars World true 2 None, ("Milky Way", "Voie lactée"),
        ("How bright the sky is.", "L'éclat du ciel."),
        [("Very faint", "Très faible"), ("Faint", "Faible"), ("Normal", "Normal"), ("Bright", "Vif"), ("Very bright", "Très vif")];
    Belts World true 1 Some([0, 1, 1, 1]), ("Asteroid belts", "Ceintures d'astéroïdes"),
        ("Their clouds of points, seen from afar.", "Leurs nuages de points, vus de loin."),
        [("Off", "Masquées"), ("On", "Affichées")];
    Rings World true 1 Some([1, 1, 1, 1]), ("Planets' rings", "Anneaux des planètes"),
        ("Saturn's, and the fainter ones.", "Ceux de Saturne, et les plus discrets."),
        [("Off", "Masqués"), ("On", "Affichés")];
    Streaks World true 3 Some([1, 2, 3, 3]), ("Ultra-boost streaks", "Traînées de l'ultra-boost"),
        ("The lights rushing past.", "Les lumières qui défilent."),
        [("Off", "Aucune"), ("Few", "Peu"), ("Many", "Beaucoup"), ("All", "Toutes")];
    People World true 2 Some([0, 1, 2, 3]), ("People's distance", "Distance des personnages"),
        ("How far the station's people are drawn.", "Jusqu'où les habitants de la station sont dessinés."),
        [("40 m", "40 m"), ("70 m", "70 m"), ("110 m", "110 m"), ("200 m", "200 m")];
    Life World true 2 Some([1, 2, 2, 3]), ("Wild life", "Vie sauvage"),
        ("How many creatures live on the worlds beyond the solar system.",
         "Combien de créatures peuplent les mondes hors du système solaire."),
        [("None", "Aucune"), ("Sparse", "Rare"), ("Normal", "Normale"), ("Teeming", "Foisonnante")];
    Meshes World true 1 Some([0, 1, 1, 2]), ("Display of constructions", "Affichage des constructions"),
        ("How much is sent to the graphics card at once: faster may stutter.",
         "Combien est envoyé à la carte graphique à la fois : plus vite peut saccader."),
        [("Gentle", "Doux"), ("Normal", "Normal"), ("Fast", "Rapide")];
}

pub const PRESETS: [Words; 4] = [
    ("Low", "Bas"),
    ("Medium", "Moyen"),
    ("High", "Élevé"),
    ("Ultra", "Ultra"),
];

/// The choice made for each setting.
#[derive(Resource, Clone, PartialEq, Debug)]
pub struct Graphics([u8; SPECS.len()]);

impl Default for Graphics {
    fn default() -> Self {
        let mut all = [0; SPECS.len()];
        for (value, spec) in all.iter_mut().zip(SPECS) {
            *value = spec.normal;
        }
        Graphics(all)
    }
}

impl Spec {
    /// Whether it is offered here.
    pub fn offered(&self) -> bool {
        self.web || !cfg!(target_arch = "wasm32")
    }
}

impl Graphics {
    pub fn get(&self, param: Param) -> usize {
        self.0[param as usize] as usize
    }

    pub fn set(&mut self, param: Param, value: usize) {
        let most = SPECS[param as usize].choices.len() - 1;
        self.0[param as usize] = value.min(most) as u8;
    }

    /// What its choice stands for, from a list as long as its choices.
    pub fn pick<T: Copy>(&self, param: Param, values: &[T]) -> T {
        debug_assert_eq!(values.len(), SPECS[param as usize].choices.len());
        values[self.get(param).min(values.len() - 1)]
    }

    pub fn give(&mut self, preset: usize) {
        for spec in SPECS {
            if let Some(values) = spec.presets {
                self.set(spec.param, values[preset] as usize);
            }
        }
    }

    /// The preset it is, if it is one.
    pub fn preset(&self) -> Option<usize> {
        (0..PRESETS.len()).find(|preset| {
            SPECS.iter().filter(|s| s.offered()).all(|spec| {
                spec.presets
                    .is_none_or(|v| v[*preset] as usize == self.get(spec.param))
            })
        })
    }

    /// As it is kept: `Bloom=2;Fov=3;...`, only what was changed.
    pub fn written(&self) -> String {
        SPECS
            .iter()
            .filter(|s| self.get(s.param) != s.normal as usize)
            .map(|s| format!("{:?}={}", s.param, self.get(s.param)))
            .collect::<Vec<_>>()
            .join(";")
    }

    /// Read back, whatever it no longer knows left out. `low`, `medium`, `high` and `ultra` are the
    /// presets.
    pub fn read(text: &str) -> Self {
        let mut all = Graphics::default();
        for part in text.trim().split(';') {
            let preset = PRESETS.iter().position(|p| p.0.eq_ignore_ascii_case(part));
            if let Some(preset) = preset {
                all.give(preset);
            } else if let Some((name, value)) = part.split_once('=')
                && let Some(spec) = SPECS.iter().find(|s| format!("{:?}", s.param) == name)
                && let Ok(value) = value.parse()
            {
                all.set(spec.param, value);
            }
        }
        all
    }

    /// How many times its width away a chunk of ground splits.
    pub fn ground_split(&self) -> f64 {
        self.pick(Param::Ground, &[1.1, 1.45, 1.8, 2.3, 2.9])
    }

    /// Chunks of ground built at once, and shown for the first time in a frame, at most.
    pub fn ground_speed(&self) -> (usize, usize) {
        self.pick(Param::GroundSpeed, &[(8, 3), (24, 8), (48, 20)])
    }

    /// The finest levels of the ground, whose chunks cast shadows.
    pub fn ground_shadows(&self) -> u8 {
        self.pick(Param::GroundShadows, &[0, 2, 4, 6])
    }

    pub fn lamps(&self) -> usize {
        self.pick(Param::Lamps, &[12, 20, 28, 40, crate::station::LIGHTS])
    }

    pub fn people(&self) -> f32 {
        self.pick(Param::People, &[40.0, 70.0, 110.0, 200.0])
    }

    /// How far names are read over heads.
    pub fn names(&self) -> f32 {
        self.pick(Param::Names, &[0.0, 20.0, 40.0, 80.0, 150.0])
    }

    /// Names at most in space.
    pub fn bodies(&self) -> usize {
        self.pick(Param::Bodies, &[0, 5, 15, usize::MAX])
    }

    /// The share of the ultra-boost's streaks drawn.
    pub fn streaks(&self) -> f32 {
        self.pick(Param::Streaks, &[0.0, 0.3, 0.65, 1.0])
    }

    /// Triangles sent to the graphics card in a frame.
    pub fn triangles(&self) -> usize {
        let usual = crate::voxel::TRIANGLES_PER_FRAME;
        self.pick(Param::Meshes, &[usual * 2 / 5, usual, usual * 3])
    }

    pub fn first_person(&self) -> bool {
        self.get(Param::View) == 0
    }

    /// What the mouse's motion is multiplied by, across and up.
    pub fn mouse(&self) -> Vec2 {
        let k = self.pick(
            Param::Sensitivity,
            &[0.4, 0.6, 0.8, 1.0, 1.25, 1.5, 2.0, 3.0],
        );
        Vec2::new(k, if self.get(Param::InvertY) == 1 { -k } else { k })
    }

    /// How loud the music (or the rest) is.
    pub fn loudness(&self, music: bool) -> f32 {
        let param = if music {
            Param::MusicVolume
        } else {
            Param::SoundVolume
        };
        self.pick(param, &[0.0, 0.25, 0.5, 0.75, 1.0, 1.5])
    }

    pub fn sky(&self) -> f32 {
        self.pick(Param::Stars, &[0.3, 0.6, 0.9, 1.3, 1.8])
    }
}

/// Drawn only while a setting is on.
#[derive(Component)]
pub struct DrawnIf(pub Param);

/// Off in captures: their window stays as it was made.
#[derive(Resource)]
struct WindowIsTheirs(bool);

pub struct GraphicsPlugin {
    /// What a capture is given instead of what is kept (`--graphics`).
    pub given: Option<String>,
    pub capture: bool,
}

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        let kept = self.given.clone().or_else(crate::memory::graphics);
        let first = || {
            let mut graphics = Graphics::default();
            if crate::touch::on() {
                // A phone: light, and its many pixels not all of them drawn.
                graphics.give(0);
                graphics.set(Param::Scale, 1);
            }
            graphics
        };
        app.insert_resource(kept.map_or_else(first, |k| Graphics::read(&k)))
            .insert_resource(WindowIsTheirs(!self.capture))
            .add_systems(
                Update,
                (
                    (keep, window).run_if(resource_changed::<Graphics>),
                    (view, light)
                        .run_if(resource_changed::<Graphics>.or_else(camera_or_light_added)),
                    draw_or_not,
                    sunlight,
                    ambient,
                    interface,
                ),
            )
            .add_systems(PostUpdate, resolution);
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(Last, pace);
    }
}

fn camera_or_light_added(
    cameras: Query<(), Added<MainCamera>>,
    lights: Query<(), Added<DirectionalLight>>,
) -> bool {
    !cameras.is_empty() || !lights.is_empty()
}

fn keep(graphics: Res<Graphics>, mut before: Local<Option<String>>) {
    let now = graphics.written();
    if before.as_ref().is_some_and(|b| *b != now) {
        crate::memory::keep_graphics(&now);
    }
    *before = Some(now);
}

/// How large the interface is: as asked; smaller on a phone's low screen, but still to be read.
fn interface(
    graphics: Res<Graphics>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
) {
    let asked = graphics.pick(Param::Ui, &[0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2]);
    let room = match windows.single() {
        Ok(window) if crate::touch::on() => {
            let low = window.height().min(window.width());
            (low / 455.0).clamp(0.76, 1.0)
        }
        _ => 1.0,
    };
    let wanted = asked * room;
    if (scale.0 - wanted).abs() > 0.001 {
        scale.0 = wanted;
    }
}

fn window(
    graphics: Res<Graphics>,
    theirs: Res<WindowIsTheirs>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut winit: ResMut<bevy::winit::WinitSettings>,
    mut sized: Local<usize>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if !theirs.0 || cfg!(target_arch = "wasm32") {
        return;
    }
    let mode = match graphics.get(Param::Window) {
        0 => WindowMode::Windowed,
        1 => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
        _ => WindowMode::Fullscreen(MonitorSelection::Current, VideoModeSelection::Current),
    };
    if window.mode != mode {
        window.mode = mode;
    }
    let size = graphics.get(Param::Size);
    if size != *sized && mode == WindowMode::Windowed {
        let sizes = [
            None,
            Some((1280.0, 720.0)),
            Some((1600.0, 900.0)),
            Some((1920.0, 1080.0)),
            Some((2560.0, 1440.0)),
        ];
        if let Some((width, height)) = graphics.pick(Param::Size, &sizes) {
            window.resolution.set(width, height);
        }
        *sized = size;
    }
    let present = graphics.pick(
        Param::Vsync,
        &[PresentMode::AutoNoVsync, PresentMode::AutoVsync],
    );
    if window.present_mode != present {
        window.present_mode = present;
    }
    let ahead = std::num::NonZeroU32::new(graphics.get(Param::Latency) as u32 + 1);
    if window.desired_maximum_frame_latency != ahead {
        window.desired_maximum_frame_latency = ahead;
    }
    let every = |fps: u64| {
        bevy::winit::UpdateMode::reactive_low_power(std::time::Duration::from_micros(
            1_000_000 / fps,
        ))
    };
    winit.unfocused_mode = match graphics.get(Param::Idle) {
        0 => bevy::winit::UpdateMode::Continuous,
        1 => every(60),
        2 => every(30),
        _ => every(10),
    };
}

/// What is set on the camera.
fn view(
    mut commands: Commands,
    graphics: Res<Graphics>,
    mut cameras: Query<(Entity, &mut Projection, &mut Bloom, &mut Msaa), With<MainCamera>>,
) {
    for (camera, mut projection, mut bloom, mut msaa) in &mut cameras {
        if let Projection::Perspective(view) = &mut *projection {
            let degrees: f32 = graphics.pick(
                Param::Fov,
                &[45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 90.0],
            );
            view.fov = degrees.to_radians();
        }
        bloom.intensity = graphics.pick(Param::Bloom, &[0.0, 0.05, 0.1, 0.2]);
        let smoothing = graphics.get(Param::Smoothing);
        msaa.set_if_neq(if smoothing >= 2 {
            Msaa::Sample4
        } else {
            Msaa::Off
        });
        let mut camera = commands.entity(camera);
        if smoothing % 2 == 1 {
            let fine = [
                Sensitivity::Low,
                Sensitivity::Medium,
                Sensitivity::High,
                Sensitivity::Ultra,
            ][graphics.get(Param::Edges).min(3)];
            camera.insert(Fxaa {
                enabled: true,
                edge_threshold: fine,
                edge_threshold_min: fine,
            });
        } else {
            camera.remove::<Fxaa>();
        }
        let sharp = graphics.pick(Param::Sharpness, &[0.0, 0.25, 0.5, 0.75, 1.0]);
        if sharp > 0.0 {
            camera.insert(ContrastAdaptiveSharpening {
                enabled: true,
                sharpening_strength: sharp,
                denoise: false,
            });
        } else {
            camera.remove::<ContrastAdaptiveSharpening>();
        }
        // (In the browser the lightest, always: see `web.rs`.)
        if !cfg!(target_arch = "wasm32") {
            camera.insert(if graphics.get(Param::ShadowFilter) == 0 {
                ShadowFilteringMethod::Hardware2x2
            } else {
                ShadowFilteringMethod::Gaussian
            });
        }
    }
}

fn light(
    graphics: Res<Graphics>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<(&mut DirectionalLight, &mut CascadeShadowConfig)>,
) {
    let size = graphics.pick(Param::ShadowMap, &[512, 1024, 2048, 4096]);
    if map.size != size {
        map.size = size;
    }
    let reach: f32 = graphics.pick(Param::ShadowReach, &[60.0, 120.0, 250.0, 500.0, 1_000.0]);
    let cascades = graphics.get(Param::Cascades) + 1;
    for (mut sun, mut config) in &mut suns {
        sun.shadow_maps_enabled = graphics.get(Param::Shadows) == 1;
        *config = CascadeShadowConfigBuilder {
            num_cascades: cascades,
            first_cascade_far_bound: (reach * 0.16).max(20.0),
            maximum_distance: reach,
            ..default()
        }
        .build();
    }
}

#[allow(clippy::too_many_arguments)]
fn ambient(
    graphics: Res<Graphics>,
    time: Res<Time>,
    loading: Option<Res<crate::loading::Loading>>,
    flown: Query<&crate::ship::Ship, With<crate::ship::Helmed>>,
    feet: Query<&Footing, With<Player>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut open: Local<f32>,
    mut budget: ResMut<crate::voxel::MeshBudget>,
) {
    if loading.is_none() {
        budget.0 = graphics.triangles();
    }
    let usual: f32 = graphics.pick(Param::Ambient, &[60.0, 110.0, 160.0, 230.0, 320.0]);
    // On a world, the sky and the ground around light what the star does not.
    let frame = match flown.single() {
        Ok(ship) => Some(ship.frame),
        Err(_) => feet.single().ok().map(|f| f.frame),
    };
    let outdoors = matches!(frame, Some(mmo_protocol::nav::Frame::Ground { .. }));
    let wanted = if outdoors { 1.0 } else { 0.0 };
    *open += (wanted - *open) * (1.0 - (-time.delta_secs() * 0.8).exp());
    ambient.brightness = usual * (1.0 + 3.2 * *open);
    let (cold, plain) = (Vec3::new(0.6, 0.7, 1.0), Vec3::new(1.0, 0.95, 0.92));
    ambient.color = Color::srgb_from_array(cold.lerp(plain, *open).to_array());
}

/// How strongly the star lights. Without its shadows it would light the station's inside through
/// its hull: not aboard, then.
fn sunlight(
    graphics: Res<Graphics>,
    helm: Option<Res<Helm>>,
    feet: Query<&Footing, With<Player>>,
    mut suns: Query<&mut DirectionalLight>,
) {
    let full = graphics.pick(
        Param::Sunlight,
        &[3_500.0, 6_000.0, 9_000.0, 13_000.0, 18_000.0],
    );
    let aboard = helm.is_none_or(|h| h.ship.is_none())
        && feet
            .single()
            .is_ok_and(|f| f.frame == mmo_protocol::nav::Frame::Station);
    let wanted = if aboard && graphics.get(Param::Shadows) == 0 {
        0.0
    } else {
        full
    };
    for mut sun in &mut suns {
        if sun.illuminance != wanted {
            sun.illuminance = wanted;
        }
    }
}

fn draw_or_not(graphics: Res<Graphics>, mut things: Query<(Ref<DrawnIf>, &mut Visibility)>) {
    for (thing, mut seen) in &mut things {
        if graphics.is_changed() || thing.is_added() {
            seen.set_if_neq(crate::ui::shown(graphics.get(thing.0) > 0));
        }
    }
}

/// The camera that shows the view, drawn smaller or larger than the screen, under the interface.
#[derive(Component)]
struct Stretched;

/// At another scale than the screen's, the view is drawn to an image, which then fills the screen.
#[allow(clippy::too_many_arguments)]
fn resolution(
    mut commands: Commands,
    graphics: Res<Graphics>,
    mut resized: MessageReader<WindowResized>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(Entity, Ref<MainCamera>)>,
    stretched: Query<Entity, With<Stretched>>,
    mut images: ResMut<Assets<Image>>,
    mut last: Local<Option<(UVec2, bool)>>,
) {
    let moved = resized.read().count() > 0;
    let (Ok(window), Ok((camera, marker))) = (windows.single(), cameras.single()) else {
        return;
    };
    if !moved && !graphics.is_changed() && !marker.is_added() {
        return;
    }
    let scale: f32 = graphics.pick(Param::Scale, &[0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.25, 1.5]);
    let full = window.physical_size();
    let size = (full.as_vec2() * scale).round().as_uvec2();
    let crisp = graphics.get(Param::Filter) == 1;
    let wanted = (scale != 1.0 && size.min_element() > 0).then_some((size, crisp));
    if *last == wanted && !marker.is_added() {
        return;
    }
    *last = wanted;
    for entity in &stretched {
        commands.entity(entity).despawn();
    }
    let Some((size, crisp)) = wanted else {
        commands.entity(camera).insert(RenderTarget::default());
        return;
    };
    let mut image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    let filter = if crisp {
        ImageFilterMode::Nearest
    } else {
        ImageFilterMode::Linear
    };
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: filter,
        min_filter: filter,
        ..default()
    });
    let handle = images.add(image);
    commands
        .entity(camera)
        .insert(RenderTarget::Image(ImageRenderTarget {
            handle: handle.clone(),
            // What is placed over the view is measured as on the screen.
            scale_factor: window.scale_factor() * scale,
        }));
    commands.spawn((
        Stretched,
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Off,
        IsDefaultUiCamera,
    ));
    commands.spawn((
        Stretched,
        ImageNode::new(handle),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(i32::MIN),
        Pickable::IGNORE,
    ));
}

/// No more frames a second than asked.
#[cfg(not(target_arch = "wasm32"))]
fn pace(
    graphics: Res<Graphics>,
    theirs: Res<WindowIsTheirs>,
    mut next: Local<Option<std::time::Instant>>,
) {
    let most = graphics.pick(Param::Limit, &[0u64, 30, 60, 75, 90, 120, 144, 165, 240]);
    if most == 0 || !theirs.0 {
        *next = None;
        return;
    }
    let frame = std::time::Duration::from_nanos(1_000_000_000 / most);
    let now = std::time::Instant::now();
    let due = next.unwrap_or(now);
    if due > now {
        std::thread::sleep(due - now);
    }
    // (Late, it does not run after what was missed.)
    *next = Some(due.max(now) + frame);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_its_choices_and_is_read_back() {
        assert!(SPECS.len() >= 45, "{}", SPECS.len());
        for (k, spec) in SPECS.iter().enumerate() {
            assert_eq!(spec.param as usize, k);
            let most = spec.choices.len() as u8;
            assert!(most >= 2 && spec.normal < most, "{:?}", spec.param);
            assert!(spec.presets.is_none_or(|p| p.iter().all(|v| *v < most)));
        }
        for (tab, ..) in TABS {
            let rows = SPECS.iter().filter(|s| s.tab == tab).count();
            assert!((8..=14).contains(&rows), "{tab:?} {rows}");
        }
        let mut graphics = Graphics::default();
        assert_eq!(graphics.written(), "");
        graphics.set(Param::Fov, 6);
        graphics.set(Param::Lamps, 2);
        let back = Graphics::read(&format!("{};Gone=3;Bloom=x", graphics.written()));
        assert_eq!(back.get(Param::Fov), 6);
        assert_eq!(back, graphics);
        graphics.set(Param::Lamps, 99);
        assert_eq!(graphics.get(Param::Lamps), 4);
        for preset in 0..4 {
            graphics.give(preset);
            assert_eq!(graphics.preset(), Some(preset));
            // Taste is left alone.
            assert_eq!(graphics.get(Param::Fov), 6);
        }
        assert_eq!(Graphics::read("ultra").preset(), Some(3));
        // Every list of values is as long as its choices.
        for spec in SPECS {
            for value in 0..spec.choices.len() {
                let mut g = Graphics::default();
                g.set(spec.param, value);
                g.ground_split();
                g.ground_speed();
                g.ground_shadows();
                g.lamps();
                g.people();
                g.names();
                g.bodies();
                g.streaks();
                g.triangles();
                g.sky();
            }
        }
    }
}
