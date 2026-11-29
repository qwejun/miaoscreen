//! The procedural cat's place in the catalog and in the input contract.
//!
//! The cat is not a package, so every claim the page makes about it — that it is
//! a card, that it offers a skin per coat, that pressing a skin selects it — is
//! made by code with no package to read. These tests are what keeps those claims
//! true as the rest of the catalog moves.

use super::*;
use crate::settings::model_projection::settings_model_catalog;
use bongocat_input::{HandSide, PhysicalKey};
use bongocat_kurocat::CoatTheme;
use bongocat_kurocat::keymap::{from_hid, prefers_viewer_left_paw};
use std::collections::BTreeSet;

#[test]
fn the_catalog_offers_the_procedural_cat_with_one_skin_per_coat() {
    let base = tempdir().expect("temp directory");
    let layout = StorageLayout::under(base.path(), crate::BUILD_ENVIRONMENT);
    let application = Application::start_with_layout(layout).expect("start application");

    let catalog = settings_model_catalog(&application);
    let cat = catalog.entries.first().expect("the cat leads the catalog");
    // The cat is always available, so it has to be somewhere in the grid whatever
    // the scan found; leading is what makes that true without a second rule.
    assert_eq!(cat.origin, SettingsModelOrigin::BuiltIn);
    assert!(cat.directory.is_none(), "the cat has no folder to open");
    assert!(cat.skins.len() == CoatTheme::ALL.len(), "one skin per coat");

    // The card's own id is one of its skins, which is what lets the row show
    // which look is on screen instead of four unselected choices.
    assert!(
        cat.skins.iter().any(|skin| skin.id == cat.id),
        "the selected look is one of the skins"
    );

    // Every skin id resolves, and together they cover every coat: an id that did
    // not resolve would be a button that does nothing, and two skins naming one
    // coat would be a coat nobody can reach.
    let coats: BTreeSet<_> = cat
        .skins
        .iter()
        .map(|skin| {
            crate::model_listing::procedural_appearance(&skin.id)
                .expect("a skin id names a look")
                .coat
                .index()
        })
        .collect();
    assert_eq!(coats.len(), CoatTheme::ALL.len());

    application.shutdown().expect("clean shutdown");
}

#[test]
fn a_skin_changes_the_coat_and_leaves_the_other_axes_alone() {
    // Start from a look that is not the default on the other two axes, so a skin
    // that reset them would be caught.
    let current = bongocat_kurocat::Appearance {
        coat: CoatTheme::Siamese,
        keyboard: bongocat_kurocat::KeyboardTheme::RetroCream,
        eyes: bongocat_kurocat::EyeTheme::WarmAmber,
    };
    for coat in CoatTheme::ALL {
        let next = bongocat_kurocat::Appearance { coat, ..current };
        let id = crate::model_listing::procedural_model_id(next);
        let restored = crate::model_listing::procedural_appearance(&id)
            .expect("a skin id names a look");
        assert_eq!(restored, next, "the id round-trips through the selection");
        assert_eq!(restored.keyboard, current.keyboard);
        assert_eq!(restored.eyes, current.eyes);
    }
}

#[test]
fn the_cat_is_bound_to_every_key_it_can_draw() {
    let bindings = crate::model_input::input_bindings_for_procedural_model();
    let mut left = 0;
    let mut right = 0;
    for usage in 0..=0xe7 {
        let Some(key) = from_hid(usage) else {
            continue;
        };
        let hand = bindings
            .hand_for(PhysicalKey::from_hid_usage(usage))
            .expect("a key the cat draws is bound");
        if prefers_viewer_left_paw(key) {
            assert_eq!(hand, HandSide::Left, "{key:?} belongs to the left paw");
            left += 1;
        } else {
            assert_eq!(hand, HandSide::Right, "{key:?} belongs to the right paw");
            right += 1;
        }
    }
    // The board the painter draws is sixty-three keys, and a table that covered
    // fewer would be a key that lights up with no paw reaching for it.
    assert_eq!(left + right, 63);
    assert!(left > 0 && right > 0, "neither paw is idle");

    // A keycap nobody can see gets no hand: the press would move a paw for
    // artwork that does not exist.
    assert!(
        bindings
            .hand_for(PhysicalKey::from_hid_usage(0xf0))
            .is_none(),
        "a usage the painter has no keycap for is not bound"
    );
}
