//! Fields one types in: the searches of the navigation and of the Compas's materials. A click on
//! one gives it the keyboard; while it has it, what is typed goes there and the game's keys do
//! nothing (one does not walk off while writing a name). Enter, Escape or a click elsewhere gives
//! the keyboard back.

use bevy::input::InputSystems;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;

use crate::ui::{self, ACCENT, BRIGHT, SOFT};

pub struct TypingPlugin;

impl Plugin for TypingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Typing>()
            .add_systems(PreUpdate, type_in.after(InputSystems))
            .add_systems(Update, (focus, show).chain());
    }
}

/// The field that has the keyboard, if one has.
#[derive(Resource, Default)]
pub struct Typing(pub Option<Entity>);

/// What is written in a field, and what it says while empty.
#[derive(Component, Default)]
pub struct Field {
    pub text: String,
    pub hint: String,
}

#[derive(Component)]
struct FieldText;

/// How long a field's text may be.
pub const LONGEST: usize = 40;

/// A field, so wide, saying `hint` while nothing is written in it.
pub fn field(hint: impl Into<String>, width: Val) -> impl Bundle {
    let hint = hint.into();
    (
        Field {
            text: String::new(),
            hint: hint.clone(),
        },
        Button,
        Node {
            width,
            height: Val::Px(30.0),
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(Val::Px(10.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(ui::WELL),
        BorderColor::all(SOFT.with_alpha(0.35)),
        children![(
            FieldText,
            Pickable::IGNORE,
            ui::label(hint, 13.0, 500, SOFT.with_alpha(0.7))
        )],
    )
}

/// What is typed goes to the field that has the keyboard, and nothing else hears it.
fn type_in(
    mut typing: ResMut<Typing>,
    mut typed: MessageReader<KeyboardInput>,
    mut fields: Query<&mut Field>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut named: ResMut<ButtonInput<Key>>,
) {
    let Some(entity) = typing.0 else {
        typed.clear();
        return;
    };
    let Ok(mut field) = fields.get_mut(entity) else {
        typing.0 = None;
        return;
    };
    for input in typed.read() {
        if !input.state.is_pressed() {
            continue;
        }
        match &input.logical_key {
            Key::Backspace => {
                field.text.pop();
            }
            Key::Enter | Key::Escape | Key::Tab => typing.0 = None,
            Key::Space if field.text.chars().count() < LONGEST => field.text.push(' '),
            Key::Character(written) => {
                for c in written.chars().filter(|c| !c.is_control()) {
                    if field.text.chars().count() < LONGEST {
                        field.text.push(c);
                    }
                }
            }
            _ => {}
        }
    }
    keys.reset_all();
    named.reset_all();
}

/// A click on a field gives it the keyboard; a click elsewhere, or the field hidden, takes it back.
fn focus(
    buttons: Res<ButtonInput<MouseButton>>,
    mut typing: ResMut<Typing>,
    fields: Query<(Entity, &Interaction, &InheritedVisibility), With<Field>>,
) {
    // (On a phone its own keyboard comes up: `touch.rs`.)
    if buttons.just_pressed(MouseButton::Left) && !(crate::touch::on() && crate::phone::WRITES) {
        typing.0 = fields
            .iter()
            .find(|(_, i, seen)| **i == Interaction::Pressed && seen.get())
            .map(|(e, _, _)| e);
    }
    if let Some(entity) = typing.0
        && fields.get(entity).is_ok_and(|(_, _, seen)| !seen.get())
    {
        typing.0 = None;
    }
}

/// The fields' texts, and a caret in the one being typed in.
fn show(
    time: Res<Time>,
    typing: Res<Typing>,
    mut fields: Query<(Entity, &Field, &Children, &mut BorderColor)>,
    mut texts: Query<(&mut Text, &mut TextColor), With<FieldText>>,
) {
    let blink = ((time.elapsed_secs() * 2.0) as u32).is_multiple_of(2);
    for (entity, field, children, mut border) in &mut fields {
        let typed = typing.0 == Some(entity);
        border.set_if_neq(BorderColor::all(if typed {
            ACCENT
        } else {
            SOFT.with_alpha(0.35)
        }));
        let (words, color) = match (field.text.is_empty(), typed) {
            (true, false) => (field.hint.clone(), SOFT.with_alpha(0.7)),
            (_, true) => (
                format!("{}{}", field.text, if blink { "|" } else { " " }),
                BRIGHT,
            ),
            (false, false) => (field.text.clone(), BRIGHT),
        };
        for child in children.iter() {
            if let Ok((mut text, mut tint)) = texts.get_mut(child) {
                ui::set_text(&mut text, &words);
                tint.set_if_neq(TextColor(color));
            }
        }
    }
}

/// Whether a name answers a search: every word of it is in the name, whatever the case and the
/// accents.
pub fn matches(name: &str, search: &str) -> bool {
    let name = plain(name);
    plain(search)
        .split_whitespace()
        .all(|word| name.contains(word))
}

/// Lower case, without accents.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'û' | 'ü' | 'ù' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_names_whatever_the_case_and_the_accents() {
        assert!(matches("Éternelle Rencontre", "eter"));
        assert!(matches("Néon cyan", "NEON cy"));
        assert!(matches("Tau Ceti e", "ceti tau"));
        assert!(!matches("Proxima b", "tau"));
        assert!(matches("Proxima b", ""));
    }
}
