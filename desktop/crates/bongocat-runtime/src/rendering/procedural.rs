//! The model that is drawn from arithmetic instead of loaded from a package.
//!
//! Every other model in the product arrives as a directory of Cubism documents
//! and is evaluated through `Live2dModel`. KuroCat has none of that: its
//! polygons are computed per frame from springs, and the only asset it needs is a
//! one-pixel palette row it can generate itself. So it does not fit
//! [`ActiveRenderModel`] — which exists to hold a loaded model and its motion
//! layers — and lives beside it instead, publishing into the same channel.
//!
//! That the frame is an ordinary [`RenderSnapshot`] is the whole trick: the
//! overlay draws it, the round panel rasterises it, and neither of them learns
//! that this cat came from code rather than from a mesher.
//!
//! The commit handshake is the same one a package model uses, because the reason
//! for it is the same reason: the overlay has to build GPU resources from the
//! texture before it draws a frame that samples it, and a frame published before
//! that is a frame that would draw black.

use super::*;

use bongocat_kurocat::{Appearance, CatView, KurocatModel};

use std::path::PathBuf;

/// The procedural cat the renderer is driving, once its commit has come back.
pub(crate) struct ProceduralModel {
    pub(crate) model: KurocatModel,
    pub(crate) resources: Arc<bongocat_render::RenderResources>,
    pub(crate) model_generation: u64,
    pub(crate) next_frame_number: u64,
    pub(crate) last_evaluated_at: Option<Duration>,
}

/// A procedural cat whose first frame has been published and not yet
/// acknowledged.
pub(crate) struct PendingProcedural {
    pub(crate) token: ModelCommitToken,
    pub(crate) model: ProceduralModel,
}

/// Where this appearance's palette texture lives.
///
/// A file rather than a buffer because that is how the render layer loads
/// textures: it validates a path once and uploads it. Naming it after the
/// appearance keeps two skins from overwriting each other's bytes, so switching
/// back to a coat that was used before does not race whatever the last switch
/// wrote.
pub(crate) fn palette_path(appearance: Appearance) -> PathBuf {
    std::env::temp_dir().join(format!(
        "bongocat-kurocat-{}-{}.png",
        appearance.key(),
        std::process::id()
    ))
}

/// Where the person's picture lands once it has been fitted to the canvas.
///
/// One name for the whole process rather than one per background: the panel
/// loads this by path when the model is staged, and a stale file from a
/// previous picture would be a background nobody chose.
pub(crate) fn background_path() -> PathBuf {
    std::env::temp_dir().join(format!("bongocat-kurocat-background-{}.png", std::process::id()))
}

impl RuntimeRenderer {
    /// Stages the procedural cat and publishes its first frame.
    ///
    /// The caller is expected to have sent nothing else; a Live2D model that
    /// is still active is dropped here, because two frame sources publishing into
    /// one channel is the overlay drawing whichever arrived last.
    pub(crate) fn prepare_procedural(
        &mut self,
        command_sequence: u64,
        appearance: Appearance,
        background: Option<&std::path::Path>,
    ) -> Result<ModelCommitToken, RuntimeRenderErrorCode> {
        let model = KurocatModel::new(appearance);
        let path = palette_path(appearance);
        // Written through a sibling and renamed so a concurrent reader never
        // sees half a PNG: the loser of the race reads a complete file either
        // way.
        let staging = path.with_extension("png.tmp");
        model
            .palette_png(&staging)
            .map_err(|_| RuntimeRenderErrorCode::ModelLoadFailed)?;
        std::fs::rename(&staging, &path).map_err(|_| RuntimeRenderErrorCode::ModelLoadFailed)?;

        let resources = Arc::new(match background {
            Some(source) => {
                // The picture is fitted to the canvas here rather than by the
                // person choosing it: the canvas is a property of the model, and
                // a 12-megapixel photo is not something to send down a socket.
                let fitted = background_path();
                let staging = fitted.with_extension("png.tmp");
                let size = bongocat_kurocat::write_background_png(source, &staging)
                    .map_err(|_| RuntimeRenderErrorCode::ModelLoadFailed)?;
                std::fs::rename(&staging, &fitted)
                    .map_err(|_| RuntimeRenderErrorCode::ModelLoadFailed)?;
                model.resources_with_background(path, fitted, size)
            }
            None => model.resources(path),
        });
        let model_generation = self.next_model_generation;
        let token = ModelCommitToken {
            command_sequence,
            model_generation,
        };
        let mut snapshot = model.frame(&CatView::rest());
        snapshot.mirror_horizontal = self.model_settings.mirror;
        self.producer
            .publish(RenderFrame {
                transport_sequence: self.next_transport_sequence,
                model_generation,
                frame_number: 0,
                model_commit: Some(token),
                resources: Arc::clone(&resources),
                snapshot: Arc::new(snapshot),
            })
            .map_err(|_| RuntimeRenderErrorCode::TransportClosed)?;
        self.next_model_generation = self.next_model_generation.wrapping_add(1);
        self.next_transport_sequence = self.next_transport_sequence.wrapping_add(1);
        self.active = None;
        self.pending = None;
        self.procedural = None;
        self.procedural_pending = Some(PendingProcedural {
            token,
            model: ProceduralModel {
                model,
                resources,
                model_generation,
                next_frame_number: 1,
                last_evaluated_at: None,
            },
        });
        Ok(token)
    }

    /// Puts the staged cat on screen. The token has to be the one the overlay
    /// acknowledged, or a slower commit would replace a newer cat.
    pub(crate) fn commit_procedural(&mut self, token: ModelCommitToken) -> bool {
        let Some(pending) = self.procedural_pending.take() else {
            return false;
        };
        if pending.token != token {
            self.procedural_pending = Some(pending);
            return false;
        }
        self.procedural = Some(pending.model);
        true
    }

    /// Drops the staged cat, for an overlay that could not build its resources.
    pub(crate) fn reject_procedural(&mut self, token: ModelCommitToken) -> bool {
        if self
            .procedural_pending
            .as_ref()
            .is_some_and(|pending| pending.token == token)
        {
            self.procedural_pending = None;
            true
        } else {
            false
        }
    }

    /// One frame of the procedural cat, from the same input every other model
    /// gets.
    pub(crate) fn evaluate_procedural(
        &mut self,
        input: ModelInputSnapshot,
        now: Duration,
    ) -> Result<RenderEvaluation, RuntimeRenderErrorCode> {
        let Some(procedural) = &mut self.procedural else {
            return Ok(RenderEvaluation::default());
        };
        let elapsed = match procedural.last_evaluated_at {
            Some(previous) if now >= previous => now - previous,
            // A clock that went backwards is a session that was resumed; the
            // springs restart from rest rather than take a step of negative
            // time.
            Some(_) => Duration::ZERO,
            None => Duration::ZERO,
        };
        procedural.last_evaluated_at = Some(now);

        if self.model_settings.ignore_pointer {
            procedural.model.look_forward();
        } else {
            let horizontal = if self.model_settings.mirror_pointer_tracking_horizontal {
                -1.0
            } else {
                1.0
            };
            let vertical = if self.model_settings.mirror_pointer_tracking_vertical {
                -1.0
            } else {
                1.0
            };
            procedural
                .model
                .look_normalized(input.pointer_x * horizontal, input.pointer_y * vertical);
        }
        procedural.model.set_held_presses(input.key_presses);
        procedural
            .model
            .set_mouse_buttons(input.mouse_left_down, input.mouse_right_down);

        let mut snapshot = procedural.model.advance(elapsed.as_secs_f32());
        snapshot.mirror_horizontal = self.model_settings.mirror;
        self.producer
            .publish(RenderFrame {
                transport_sequence: self.next_transport_sequence,
                model_generation: procedural.model_generation,
                frame_number: procedural.next_frame_number,
                model_commit: None,
                resources: Arc::clone(&procedural.resources),
                snapshot: Arc::new(snapshot),
            })
            .map_err(|_| RuntimeRenderErrorCode::TransportClosed)?;
        procedural.next_frame_number = procedural.next_frame_number.wrapping_add(1);
        self.next_transport_sequence = self.next_transport_sequence.wrapping_add(1);
        Ok(RenderEvaluation {
            rendered: true,
            ..RenderEvaluation::default()
        })
    }
}
