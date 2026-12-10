// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Animation layers (Clips Kitty, PATCHES.md section 15): the blend an
//! item is flattened with.
//!
//! Clips Kitty puts each HyperFrames animation on a lane of its own and
//! marks the item with `"kittyBlend": "display"`, kept in the item's
//! residual (concat-doc's `kitty` module). Such an item, while its own
//! blend is Normal, is drawn with the display-gamma "over"
//! ([`concat_core::timeline::Blend::Display`]): mixed in the stored 2.4
//! gamma, as the browser HyperFrames films in and FFmpeg's `overlay` mix,
//! rather than in light. A see-through panel then looks as dark as it did
//! where it was made.
//!
//! The choice is made here, while flattening, and handed on as the
//! blend's name ("kitty-display"), which `Blend::parse` reads; the window
//! asks [`wants_display`] where it maps a document blend to the engine's.
//! The item's own `blend` is never written: the Inspector still shows
//! Normal, a pick from its menu wins over the key, and upstream Concat
//! reading the project ignores the key and draws Normal.

use concat_core::timeline::Blend as EngineBlend;
use concat_doc::model::{Blend, Item};

/// The residual key Clips Kitty sets on an animation layer.
pub const KEY: &str = "kittyBlend";

/// The key's one value that means anything.
pub const DISPLAY: &str = "display";

/// Whether `item` is drawn with the display-gamma blend: its own blend is
/// Normal and it carries `kittyBlend: "display"`.
pub fn wants_display(item: &Item) -> bool {
    matches!(item.picture.blend, Blend::Normal)
        && concat_doc::kitty::get_str(&item.residual, KEY).as_deref() == Some(DISPLAY)
}

/// The blend name `item` is flattened with: its own, unless that is
/// Normal and the item asks for the display-gamma blend.
pub fn export_blend(item: &Item) -> &'static str {
    if wants_display(item) {
        EngineBlend::Display.name()
    } else {
        crate::flatten::blend_name(&item.picture.blend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use concat_doc::model::{Content, LaneId, Raw, Residual};
    use concat_doc::{RawId, Tick, TickLen, TypedId};

    fn item(blend: Blend, fields: &[(&str, &str)]) -> Item {
        let lane = LaneId::from_raw(RawId::from_bits(1).expect("an id"));
        let mut item = Item::new(lane, Tick::ZERO, TickLen::ONE, Content::Layer);
        item.picture.blend = blend;
        item.residual = Residual {
            fields: fields
                .iter()
                .map(|(n, v)| ((*n).to_owned(), Raw((*v).to_owned())))
                .collect(),
            derived: None,
        };
        item
    }

    #[test]
    fn the_key_flattens_to_the_display_blend() {
        let it = item(Blend::Normal, &[(KEY, r#""display""#)]);
        assert_eq!(export_blend(&it), "kitty-display");
        assert_eq!(EngineBlend::parse(export_blend(&it)), EngineBlend::Display);
    }

    #[test]
    fn a_converted_3_0_layer_reads_the_key_under_imported() {
        let it = item(
            Blend::Normal,
            &[("imported", r#"{"kittyBlend":"display"}"#)],
        );
        assert_eq!(export_blend(&it), "kitty-display");
    }

    #[test]
    fn without_the_key_the_blend_is_as_before() {
        assert_eq!(export_blend(&item(Blend::Normal, &[])), "normal");
        assert_eq!(export_blend(&item(Blend::Screen, &[])), "screen");
    }

    #[test]
    fn a_picked_blend_wins_over_the_key() {
        let it = item(Blend::Multiply, &[(KEY, r#""display""#)]);
        assert_eq!(export_blend(&it), "multiply");
    }

    #[test]
    fn any_other_value_of_the_key_changes_nothing() {
        for value in [r#""normal""#, r#""Display""#, "1", "null", r#"{"a":1}"#] {
            assert_eq!(
                export_blend(&item(Blend::Normal, &[(KEY, value)])),
                "normal"
            );
        }
    }
}
