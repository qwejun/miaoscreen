//! The model half of the settings snapshot: the catalog the Model library page
//! shows, and the progress one import action reports.

// The settings vocabulary. `super` already imports every type this module's code
// names; what follows are the sibling modules whose values it reads.
use super::*;

use super::error_mapping::*;
use crate::model_listing::{
    KUROCAT_MODEL_TITLE, procedural_appearance, procedural_model_id, preset_model_title,
};

pub(super) const fn settings_import_progress(
    progress: ModelImportProgress,
) -> SettingsModelImportProgress {
    SettingsModelImportProgress {
        stage: match progress.stage {
            ModelImportStage::Preparing => SettingsModelImportStage::Preparing,
            ModelImportStage::Copying => SettingsModelImportStage::Copying,
            ModelImportStage::Validating => SettingsModelImportStage::Validating,
            ModelImportStage::Committing => SettingsModelImportStage::Committing,
        },
        files_copied: progress.files_copied,
        bytes_copied: progress.bytes_copied,
    }
}

pub(super) fn settings_model_catalog(application: &Application) -> SettingsModelCatalog {
    match application.model_catalog() {
        Ok(entries) => {
            let mut projected = Vec::with_capacity(entries.len() + 1);
            // The procedural cat is not a package the catalog scans, so the page
            // would have no way to show it at all. It goes first because it is
            // the one model a build always has and the one a new user is most
            // likely to want; the rest keep the order the catalog reports.
            projected.push(settings_kurocat_entry(application));
            projected.extend(
                entries
                    .into_iter()
                    .map(|entry| settings_model_entry(application, entry)),
            );
            SettingsModelCatalog {
                entries: projected,
                error: None,
            }
        }
        Err(_) => SettingsModelCatalog {
            entries: Vec::new(),
            error: Some(SettingsModelCatalogError::Unavailable),
        },
    }
}

/// The card for the procedural cat.
///
/// Its identity is whichever look is selected, so the card the user pressed is
/// still the card that reads as active once the switch lands; the row of skins
/// under it names the other looks by id, and picking one is an ordinary model
/// selection rather than a command of its own.
///
/// It carries no directory: there is no folder to open, nothing to rename in one
/// and nothing to delete, and the page derives each of those affordances from
/// exactly that. Its picture is the only thing drawn from disk.
fn settings_kurocat_entry(application: &Application) -> SettingsModelEntry {
    let selected = application
        .config()
        .model
        .selected_model
        .as_ref()
        .and_then(|record| procedural_appearance(&record.id));
    let appearance = selected.unwrap_or_default();
    let id = procedural_model_id(appearance);
    let skins = bongocat_kurocat::CoatTheme::ALL
        .into_iter()
        .map(|coat| SettingsModelSkin {
            id: procedural_model_id(bongocat_kurocat::Appearance {
                coat,
                ..appearance
            }),
            title: coat.name().to_owned(),
        })
        .collect();
    SettingsModelEntry {
        title: application
            .recorded_model_title(ModelOrigin::Preset, &id)
            .map(str::to_owned)
            .unwrap_or_else(|| KUROCAT_MODEL_TITLE.to_owned()),
        cover: application.kurocat_cover_path(&id, appearance.coat),
        // Every look is addressable by its own id, and the bare `kurocat` means
        // the first one — which is also what a catalog with nothing selected
        // would show, so the card can be pressed without first being configured.
        id,
        // The cat sits at a keyboard, so the page's own badge already describes
        // it; nothing here needs a second notion of what it reacts to.
        input_mode: Some(SettingsModelMode::Keyboard),
        origin: SettingsModelOrigin::BuiltIn,
        availability: SettingsModelAvailability::Ready {
            behaviors: Vec::new(),
        },
        directory: None,
        skins,
    }
}

pub(super) fn configured_model_key(application: &Application) -> Option<SettingsModelKey> {
    let selected = application.config().model.selected_model.as_ref()?;
    Some(SettingsModelKey {
        id: selected.id.clone(),
        origin: settings_origin_from_config(selected.source),
    })
}

/// The configured gamepad-connection model switch.
///
/// A `None` target is the default and stays `None` in the snapshot: it means "the
/// last model activated for this input family", which the product resolves from
/// what happened rather than from configuration. The settings window therefore
/// shows it as its own choice instead of an empty control.
pub(super) fn settings_gamepad_auto_switch(
    switch: &GamepadAutoSwitchConfig,
) -> SettingsGamepadAutoSwitch {
    SettingsGamepadAutoSwitch {
        enabled: switch.enabled,
        connected_model: switch
            .connected_model
            .as_ref()
            .map(settings_key_from_config),
        disconnected_model: switch
            .disconnected_model
            .as_ref()
            .map(settings_key_from_config),
    }
}

pub(super) fn model_mver_input_mode(mode: bongocat_ui_protocol::SettingsMverMode) -> MverInputMode {
    match mode {
        bongocat_ui_protocol::SettingsMverMode::Standard => MverInputMode::Standard,
        bongocat_ui_protocol::SettingsMverMode::Keyboard => MverInputMode::Keyboard,
        bongocat_ui_protocol::SettingsMverMode::Gamepad => MverInputMode::Gamepad,
    }
}

pub(super) fn settings_model_mode(mode: ModelInputMode) -> SettingsModelMode {
    match mode {
        ModelInputMode::Standard => SettingsModelMode::Standard,
        ModelInputMode::Keyboard => SettingsModelMode::Keyboard,
        ModelInputMode::Gamepad => SettingsModelMode::Gamepad,
    }
}

pub(super) fn settings_model_entry(
    application: &Application,
    entry: ModelCatalogEntry,
) -> SettingsModelEntry {
    let id = entry.id().as_str().to_owned();
    let model_origin = entry.origin();
    let origin = settings_origin_from_model(model_origin);
    // The title is user-editable metadata; a model that was never renamed falls
    // back to the name the build knows it by, and only then to the id. An
    // imported model has no name of record until its import writes one, so its
    // id is the honest answer.
    let title = application
        .recorded_model_title(model_origin, &id)
        .map(str::to_owned)
        .or_else(|| match model_origin {
            ModelOrigin::Preset => preset_model_title(&id).map(str::to_owned),
            ModelOrigin::Installed => None,
        })
        .unwrap_or_else(|| id.clone());
    let input_mode = application
        .model_input_mode(model_origin, &id)
        .map(settings_model_mode);
    let availability = match entry {
        ModelCatalogEntry::Ready { snapshot, .. } => SettingsModelAvailability::Ready {
            behaviors: snapshot
                .behaviors
                .into_iter()
                .map(settings_model_behavior)
                .collect(),
        },
        ModelCatalogEntry::Invalid { code, .. } => SettingsModelAvailability::Invalid {
            diagnostic: settings_model_diagnostic(code),
        },
    };
    // The directory and the cover are read here rather than in the page: the
    // page only ever displays a path, and a model with no cover at all is
    // reported as `None` instead of a path that does not resolve. The cover a
    // preset ships lives in the bundle, so this is also where the user's
    // replacement gets its say.
    let directory = application.model_directory(model_origin, &id);
    let cover = application.model_cover_path(model_origin, &id);
    SettingsModelEntry {
        id,
        title,
        input_mode,
        origin,
        availability,
        directory,
        cover,
        // A package is one picture: switching looks inside one is not a thing the
        // package format has, so the row of choices is empty here.
        skins: Vec::new(),
    }
}

pub(super) fn settings_model_behavior(behavior: ModelBehaviorSnapshot) -> SettingsModelBehavior {
    match behavior {
        ModelBehaviorSnapshot::Motion { group, index } => {
            SettingsModelBehavior::Motion { group, index }
        }
        ModelBehaviorSnapshot::Expression { name } => SettingsModelBehavior::Expression { name },
    }
}

/// The canonical `behavior_id` spelling one behavior is stored under.
///
/// It goes through [`ModelBehaviorAction::behavior_id`] rather than formatting the
/// string here, because that is the single place that owns the spelling: the same
/// string names a behavior in a shortcut binding, in a custom row name and in the
/// random-playback selection, and two formatters would be two ways for them to
/// disagree about which behavior a row is talking about.
pub(super) fn settings_model_behavior_id(behavior: &SettingsModelBehavior) -> String {
    use bongocat_config::ModelBehaviorAction;
    match behavior {
        SettingsModelBehavior::Motion { group, index } => ModelBehaviorAction::Motion {
            group: group.clone(),
            index: *index,
        }
        .behavior_id(),
        SettingsModelBehavior::Expression { name } => {
            ModelBehaviorAction::Expression { name: name.clone() }.behavior_id()
        }
    }
}

/// Play one behavior of the model the runtime is actually running.
///
/// The request names the model it was rendered for, because a shortcut row
/// belongs to one model's behavior list and the page keeps rows for whichever
/// model is live. The runtime only plays the active model's own motions and
/// expressions, so a request whose model has since been switched away from is
/// answered with [`SettingsErrorCode::ModelBehaviorPreviewUnavailable`] instead
/// of being played against whatever is loaded now. Nothing is persisted, and
/// the failure of a preview never changes the model in use.
pub(super) fn preview_model_behavior(
    application: &Application,
    model: &SettingsModelKey,
    behavior: SettingsModelBehavior,
) -> Result<(), SettingsError> {
    let runtime = application.runtime_client().snapshot();
    let active_matches = runtime.active_model.is_some_and(|active| {
        active.id.as_str() == model.id
            && application.active_model_origin() == Some(model_origin_from_settings(model.origin))
    });
    if !active_matches {
        return Err(SettingsError::new(
            SettingsErrorCode::ModelBehaviorPreviewUnavailable,
        ));
    }

    let result = match behavior {
        SettingsModelBehavior::Motion { group, index } => application.preview_motion(group, index),
        SettingsModelBehavior::Expression { name } => application.set_expression(name),
    };
    result.map(|_| ()).map_err(map_preview_error)
}

pub(super) const fn settings_model_diagnostic(
    diagnostic: ModelDiagnostic,
) -> SettingsModelDiagnostic {
    match diagnostic {
        ModelDiagnostic::InvalidModelId => SettingsModelDiagnostic::InvalidModelId,
        ModelDiagnostic::ModelEntryAmbiguous => SettingsModelDiagnostic::ModelEntryAmbiguous,
        ModelDiagnostic::ModelEntryMissing => SettingsModelDiagnostic::ModelEntryMissing,
        ModelDiagnostic::ModelFileCountExceeded => SettingsModelDiagnostic::ModelFileCountExceeded,
        ModelDiagnostic::ModelFileTooLarge => SettingsModelDiagnostic::ModelFileTooLarge,
        ModelDiagnostic::ModelIoError => SettingsModelDiagnostic::ModelIoError,
        ModelDiagnostic::ModelJsonInvalid => SettingsModelDiagnostic::ModelJsonInvalid,
        ModelDiagnostic::ModelJsonTooLarge => SettingsModelDiagnostic::ModelJsonTooLarge,
        ModelDiagnostic::ModelMocMissing => SettingsModelDiagnostic::ModelMocMissing,
        ModelDiagnostic::ModelPackageDepthExceeded => {
            SettingsModelDiagnostic::ModelPackageDepthExceeded
        }
        ModelDiagnostic::ModelPackageSizeExceeded => {
            SettingsModelDiagnostic::ModelPackageSizeExceeded
        }
        ModelDiagnostic::ModelReferenceEscapesRoot => {
            SettingsModelDiagnostic::ModelReferenceEscapesRoot
        }
        ModelDiagnostic::ModelReferenceInvalid => SettingsModelDiagnostic::ModelReferenceInvalid,
        ModelDiagnostic::ModelReferenceSymlinkEscape => {
            SettingsModelDiagnostic::ModelReferenceSymlinkEscape
        }
        ModelDiagnostic::ModelResourceInvalid => SettingsModelDiagnostic::ModelResourceInvalid,
        ModelDiagnostic::ModelResourceMissing => SettingsModelDiagnostic::ModelResourceMissing,
        ModelDiagnostic::ModelResourceNotFile => SettingsModelDiagnostic::ModelResourceNotFile,
        ModelDiagnostic::ModelSymlinkDirectoryUnsupported => {
            SettingsModelDiagnostic::ModelSymlinkDirectoryUnsupported
        }
        ModelDiagnostic::ModelTextureDimensionExceeded => {
            SettingsModelDiagnostic::ModelTextureDimensionExceeded
        }
        ModelDiagnostic::ModelTextureInvalidPng => SettingsModelDiagnostic::ModelTextureInvalidPng,
        ModelDiagnostic::ModelTextureMissing => SettingsModelDiagnostic::ModelTextureMissing,
        ModelDiagnostic::ModelUnsupportedVersion => {
            SettingsModelDiagnostic::ModelUnsupportedVersion
        }
    }
}
